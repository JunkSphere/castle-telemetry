"""Copy only the pinned resource packs from existing release ZIPs into a clean build."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import tempfile
import zipfile


def restore(archives, target, pins):
    expected = json.loads(pins.read_text(encoding="utf-8"))
    if not expected:
        raise ValueError("Resource pack list is empty")
    for name, digest in expected.items():
        if (not re.fullmatch(r"castle-[a-zA-Z0-9._-]+\.cctpack", name)
                or ".." in name or not re.fullmatch("[0-9a-f]{64}", digest)):
            raise ValueError("Invalid pack pin")
    target.parent.mkdir(parents=True, exist_ok=True)
    if target.exists() or target.is_symlink():
        raise FileExistsError("Choose a new output folder")
    missing = set(expected)
    with tempfile.TemporaryDirectory(dir=target.parent) as temp:
        stage = Path(temp) / "packs"
        stage.mkdir()
        for path in archives:
            with zipfile.ZipFile(path) as archive:
                for member in archive.infolist():
                    name = member.filename.removeprefix("resource_packs/")
                    if name not in missing:
                        continue
                    digest = hashlib.sha256()
                    dest = stage / name
                    with archive.open(member) as src, dest.open("xb") as out:
                        while chunk := src.read(1024 * 1024):
                            digest.update(chunk)
                            out.write(chunk)
                    if digest.hexdigest() != expected[name]:
                        dest.unlink()
                        continue
                    print(f"Verified {name}")
                    missing.remove(name)
        if missing:
            raise ValueError("Missing or incorrect release packs: " + ", ".join(sorted(missing)))
        stage.rename(target)


if __name__ == "__main__":
    here = Path(__file__).resolve().parent
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archives", nargs="+", type=Path)
    parser.add_argument("--out", type=Path, default=here.parent / "resource_packs")
    parser.add_argument("--pins", type=Path, default=here / "packs.json")
    args = parser.parse_args()
    restore(args.archives, args.out, args.pins)

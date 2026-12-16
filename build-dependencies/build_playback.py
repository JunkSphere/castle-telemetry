"""Build optional local playback packs. Requires Python 3.11+ and zstandard.

From the repository root, for example:
    python build-dependencies/build_playback.py --vanilla data.zip --exe castle.exe \
        --mod example "Example Mod" 1.2 example.zip --out resource_packs/playback

Provide a data directory or a ZIP containing it for each source. Repeat --mod
for other mods. Only use a clean base installation for --vanilla. Pack contents
include game assets and should be kept private. Existing files are verified,
never replaced. Use zstandard==0.25.0 to reproduce the font encoding.
"""
import argparse
import hashlib
import io
import json
import os
from pathlib import Path, PurePosixPath
import re
import struct
import tempfile
from zipfile import ZipFile

import zstandard


MIB = 1024 * 1024
OFFSETS = (Path(__file__).resolve().parents[1] / "castle-telemetry-studio"
           / "src" / "artwork" / "english_offsets.bin")
# Keep in sync with artwork/locale.rs. Read only the supported build's text.
EXE_SHA = "c3c9e0aa7a59dc390841c80c63f894719a8618d6ac4cd786ea84c148eac2f75e"
METRICS = "synjunicode_20.fnt"
TEXTURE = "synjunicode_20_0.dds"
CATALOG = b"CTPLAY01"


def require(ok, message):
    if not ok:
        raise ValueError(message)


def encode(obj):
    return json.dumps(obj, ensure_ascii=False, separators=(",", ":")).encode()


def english(exe):
    require(exe.is_file() and not exe.is_symlink() and exe.stat().st_size == 3_171_336,
            "Unsupported game executable")
    raw = exe.read_bytes()
    require(hashlib.sha256(raw).hexdigest() == EXE_SHA, "Wrong game executable digest")
    index = OFFSETS.read_bytes()
    require(len(index) == 1214 * 4 and hashlib.sha256(index).hexdigest() ==
            "ba69f803e6245740b46cf394f99d97a9d83bd35a7bc0cb707d0994001085cbbb",
            "Wrong English text index")
    labels = {}
    for key, (start,) in enumerate(struct.iter_unpack("<I", index)):
        for end in range(start, min(start + 8192, len(raw) - 1), 2):
            if raw[end:end + 2] == b"\0\0":
                labels[key] = raw[start:end].decode("utf-16-le")
                break
    require(len(labels) == 1214, "Incomplete English text table")
    return encode(labels)


def vector(data):
    # Match artwork::movie::world::vector_bytes and serde_json's field order.
    if len(data) >= 512:
        packed = zstandard.ZstdCompressor(level=2).compress(data)
        if len(packed) < len(data):
            return "z" + packed.hex()
    return "r" + data.hex()


def screen_font(metrics, raw):
    require(metrics.startswith(b"BMF\3") and raw.startswith(b"DDS ") and len(raw) >= 128,
            "Invalid screen font")
    height, width = struct.unpack_from("<II", raw, 12)
    require(struct.unpack_from("<I", raw, 88)[0] == 32
            and struct.unpack_from("<I", raw, 104)[0] == 0xff000000
            and width * height * 4 == len(raw) - 128, "Unsupported screen font texture")
    return encode({"metrics": vector(metrics), "page": vector(raw[:128] + raw[131::4])})


def limit(p):
    if p.is_absolute() or ".." in p.parts or "bsps" in p.parts:
        return 0
    if p.parent.name == "fonts":
        return {METRICS: MIB, TEXTURE: 128 + 16 * MIB}.get(p.name, 0)
    if p.suffix == ".pak" and {"game", "levels", "maps"}.intersection(p.parent.parts):
        return 32 * MIB
    return 0


def inputs(source):
    if source.is_dir():
        for folder, _, files in os.walk(source):
            for filename in files:
                file = Path(folder) / filename
                path = PurePosixPath(file.relative_to(source).as_posix().lower())
                maximum = limit(path)
                if maximum and file.is_file() and not file.is_symlink():
                    require(0 < file.stat().st_size <= maximum, f"Invalid size for {path}")
                    yield path, file.read_bytes()
    else:
        with ZipFile(source) as archive:
            for entry in archive.infolist():
                path = PurePosixPath(entry.filename.replace("\\", "/").lower())
                maximum = limit(path)
                if maximum and not entry.is_dir():
                    require(0 < entry.file_size <= maximum, f"Invalid size for {path}")
                    yield path, archive.read(entry)


def collect(source, base, exe=None):
    pages, fonts, movies = {}, {}, {}

    def add(data):
        digest = hashlib.sha256(data).digest()
        existing = base.get(digest, pages.get(digest))
        if existing is None:
            pages[digest] = data
        else:
            require(existing == data, "SHA-256 collision")
        return digest.hex()

    for path, data in inputs(source):
        if path.parent.name == "fonts":
            require(fonts.setdefault(path.name, data) == data, "Conflicting screen fonts")
            continue
        with ZipFile(io.BytesIO(data)) as movie:
            entries = movie.infolist()
            require(len(entries) == 1 and entries[0].filename.lower().endswith(".nrec")
                    and 0 < entries[0].file_size <= 32 * MIB and movie.testzip() is None,
                    f"Invalid movie PAK {path}")
        # The capture fingerprint covers the entire original PAK, including headers.
        stem = path.stem.lower()
        require(stem not in ("", ".", "..") and len(stem.encode()) <= 100
                and stem.isprintable() and not any(c in stem for c in '\\/:"*?<>|'),
                f"Invalid movie identifier {stem!r}")
        digest = add(data)
        require(movies.setdefault(stem, digest) == digest,
                f"Conflicting PAKs for {stem}. Choose a single edition.")
    require(movies, f"No movie PAKs found in {source}")
    font = None
    if fonts or exe:
        require(len(fonts) == 2, "Incomplete screen font")
        font = add(screen_font(fonts[METRICS], fonts[TEXTURE]))
    labels = add(english(exe)) if exe else None
    # A mod can refer to an identical base page. Include only the stems
    # supplied by this edition, never input paths or archive filenames.
    catalog = CATALOG + encode({"movies": dict(sorted(movies.items())),
                                "labels": labels, "font": font})
    pages[hashlib.sha256(catalog).digest()] = catalog
    return pages


def layout(key, name, version, pages):
    require(re.fullmatch(r"[a-z0-9][a-z0-9-]{0,90}", key), "Invalid pack key")
    require(re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]{0,79}", version)
            and ".." not in version, "Invalid pack version")
    require(name and name == name.strip() and name.isprintable()
            and len(name.encode()) <= 247, "Invalid pack name")
    # Pack::first_page can read the catalog without scanning any PAKs.
    catalogs = [k for k, page in pages.items() if page.startswith(CATALOG)]
    require(len(catalogs) == 1, "Expected one playback catalog")
    keys = catalogs + sorted(pages.keys() - set(catalogs))
    index = struct.pack("<8sI", b"CCTVAN01", len(keys)) + b"".join(
        struct.pack("<32sI", digest, len(pages[digest])) for digest in keys)
    meta = encode(dict(key="playback-" + key, name=name + " playback",
                       version=version, index=hashlib.sha256(index).hexdigest()))
    trailer = meta + struct.pack("<I8s", len(meta), b"CCTMETA1")
    return f"castle-playback-{key}-{version}.cctpack", keys, index, trailer


def write_pack(folder, key, name, version, pages):
    filename, keys, index, trailer = layout(key, name, version, pages)

    def verify(path):
        with path.open("rb") as f:
            require(f.read(len(index)) == index, f"Pack index differs in {path}")
            for digest in keys:
                data = f.read(len(pages[digest]))
                require(data == pages[digest] and hashlib.sha256(data).digest() == digest,
                        f"Pack data differs in {path}")
            require(f.read(len(trailer) + 1) == trailer, f"Pack metadata differs in {path}")
            f.seek(0)
            return hashlib.file_digest(f, "sha256").hexdigest()

    folder.mkdir(parents=True, exist_ok=True)
    dest = folder / filename
    if dest.exists():
        require(not dest.is_symlink(), f"Unexpected link at {dest}")
        checksum = verify(dest)
    else:
        with tempfile.TemporaryDirectory(dir=folder) as work:
            tmp = Path(work) / "pack.tmp"
            with tmp.open("xb") as f:
                f.write(index)
                for digest in keys:
                    f.write(pages[digest])
                f.write(trailer)
            checksum = verify(tmp)
            os.link(tmp, dest)  # Publish without overwriting a concurrently created file.
    print(f"{dest}  {len(keys)} pages  {dest.stat().st_size} bytes  SHA-256 {checksum}")


def main():
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--vanilla", type=Path, required=True, help="Unmodified data folder or ZIP")
    parser.add_argument("--exe", type=Path, required=True, help="Matching castle.exe for English labels")
    parser.add_argument("--base-version", default="3.3")
    parser.add_argument("--mod", nargs=4, action="append", default=[],
                        metavar=("KEY", "NAME", "VERSION", "SOURCE"))
    parser.add_argument("--out", type=Path, default=Path("resource_packs/playback"))
    args = parser.parse_args()
    base = collect(args.vanilla, {}, args.exe)
    write_pack(args.out, "vanilla", "Vanilla", args.base_version, base)
    for key, name, version, source in args.mod:
        require(key != "vanilla", "The key vanilla is reserved")
        write_pack(args.out, key, name, version, collect(Path(source), base))


if __name__ == "__main__":
    main()

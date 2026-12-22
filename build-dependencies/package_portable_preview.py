"""Repack the tested 1.0.2 Studio and recorder releases on their native hosts."""
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tarfile
import tempfile

from build_installer import stage, sha256
from package_desktop import native_target, GUIDE

ROOT = Path(__file__).resolve().parents[1]
RELEASE = "https://github.com/JunkSphere/castle-telemetry/releases/download/"
SAMPLE = Path("examples/synthetic-scene-art-demo.cctlog")
APP = Path("Castle Telemetry Studio.app")
FOLDER = "Castle-Telemetry-Studio"
EXE = "castle-telemetry-studio"
WIN = {
    "castle-telemetry-windows.zip": "3ff71a5cc2cc37a05c5434f6950b86b0862996d7c907de26b1d7e8d88bc0f677",
    "castle-telemetry-installed.json": "6c2455c01a2b49c21f187d26ac0b82222d4cfb752907719604def10e37574989",
}
STUDIO = {
    "linux": ("tar.gz", "0924d2c6e9abe6f81d478533e92eb932814d786f9e9905aba3b2b06a1c689961"),
    "macos": ("zip", "001e83b305fee3c0efe4a60f9f7b4f239fe23b3e76599140d76493e3b3e8f625"),
}


def fetch(folder, tag, name, expected):
    output = folder / name
    subprocess.run(["curl", "--proto", "=https", "--proto-redir", "=https",
                    "--retry", "3", "-fsSL", "-o", output, RELEASE + tag + "/" + name], check=True)
    if sha256(output) != expected:
        raise ValueError(f"Unexpected digest for {name}")
    print("Verified source", name, expected, flush=True)
    return output


def extract(archive, folder, mac):
    folder.mkdir()
    if mac:
        subprocess.run(["ditto", "-x", "-k", archive, folder], check=True)
    else:
        subprocess.run(["tar", "-xzf", archive, "-C", folder], check=True)


def inventory(root):
    files = {}
    for p in root.rglob("*"):
        if p.is_symlink():
            raise ValueError(f"Unexpected symlink: {p}")
        if p.is_file():
            files[p.relative_to(root)] = sha256(p)
    return files


def prepare(work, system):
    mac = system == "macos"
    ext, checksum = STUDIO[system]
    suffix = f"v1.0.2-{system}-x86_64.{ext}"
    original = fetch(work, "v1.0.2-desktop.1", f"castle-telemetry-studio-{suffix}", checksum)
    outer = work / "original"
    extract(original, outer, mac)
    folder = work / FOLDER
    (outer if mac else outer / FOLDER).rename(folder)
    program = APP / "Contents/MacOS" / EXE if mac else Path(EXE)
    assert native_target(folder / program) == (system, "x86_64")
    if mac:
        subprocess.run(["codesign", "--verify", "--strict", folder / APP], check=True)
    for name, expected in WIN.items():
        fetch(work, "v1.0.2", name, expected)
    data = work / "payload"
    # Verifies the index, bundle contents, pack pins, loader and component hashes.
    # Only move the explicitly listed files into the portable download.
    stage("1.0.2", work, data)
    (work / "castle-telemetry-windows.zip").unlink()
    packs = APP / "Contents/Resources/resource_packs" if mac else Path("resource_packs")
    (data / "resource_packs").rename(folder / packs)
    rec = folder / "Windows-recorder"
    rec.mkdir()
    for part in ["cc-plugins", "plugins", "NOTICES.txt"]:
        (data / part).rename(rec / part)
    (data / "castle-telemetry.ini").rename(rec / "plugins/castle-telemetry.ini")
    shutil.copyfile(GUIDE, folder / GUIDE.name)
    if mac:
        shutil.copyfile(GUIDE, folder / APP / "Contents/Resources" / GUIDE.name)
        subprocess.run(["codesign", "--force", "--sign", "-", "--timestamp=none", folder / APP], check=True)
        subprocess.run(["codesign", "--verify", "--strict", folder / APP], check=True)
    required = {"plugins/castle-telemetry-v1.0.2.dll", "plugins/castle-telemetry-art-v1.0.2.exe",
                "plugins/castle-telemetry.ini", "cc-plugins/dinput8.dll", "cc-plugins/README.txt", "NOTICES.txt"}
    assert {str(p) for p in inventory(rec)} == required
    expected = inventory(folder)
    assert {p.name for p in expected if p.suffix.lower() in (".exe", ".dll")} == {
        "dinput8.dll", "castle-telemetry-v1.0.2.dll", "castle-telemetry-art-v1.0.2.exe"}
    assert {p for p in expected if p.suffix == ".cctlog"} == {SAMPLE}
    pins = json.loads((ROOT / "build-dependencies/packs.json").read_text())
    assert len(pins) == 18 and {p.name: v for p, v in expected.items() if p.parent == packs} == pins
    print("Verified 18 official packs and optional recorder files, no installer", flush=True)
    output = ROOT / "dist"
    output.mkdir()
    archive = output / ("castle-telemetry-" + suffix)
    if mac:
        subprocess.run(["ditto", "-c", "-k", "--keepParent", "--norsrc", folder, archive], check=True)
    else:
        with tarfile.open(archive, "w:gz", compresslevel=4) as t:
            t.add(folder, arcname=FOLDER)
    assert 0 < archive.stat().st_size < 2 * 1024**3
    digest = sha256(archive)
    Path(str(archive) + ".sha256").write_text(f"{digest}  {archive.name}\n", encoding="ascii")
    print("Built", archive.name, archive.stat().st_size, digest, flush=True)
    # Re-open the actual output, outside the source tree.
    unpacked = work / "unpacked"
    extract(archive, unpacked, mac)
    check = unpacked / FOLDER
    assert inventory(check) == expected
    if mac:
        subprocess.run(["codesign", "--verify", "--strict", "--verbose=2", check / APP], check=True)
    binary = check / program
    assert os.access(binary, os.X_OK) and native_target(binary) == (system, "x86_64")
    example = check / SAMPLE
    manifest = json.loads((work / "castle-telemetry-installed.json").read_bytes())
    labels = []
    for item in manifest["files"]:
        if item["kind"] == "pack" and not item["name"].startswith("castle-playback-"):
            meta = item["pack"]
            labels.append((meta["name"] + " " + meta.get("version", "")).strip())
    assert len(set(labels)) == 9
    env = os.environ.copy()
    env.pop("CT_PACK_DIR", None)
    env["XDG_DATA_HOME"] = str(work / "empty")
    for i, label in enumerate(labels):
        subprocess.run([binary, "compress", example, "--link-code", "--mod", label,
                        "-o", work / f"pack-{i}.cctlog"], check=True, timeout=120, env=env, cwd=work)
        print("Studio found", label, flush=True)
    subprocess.run([sys.executable, ROOT / "build-dependencies/check_desktop.py", binary, example],
                   check=True, timeout=300, env=env)
    cmd = [binary, "check-desktop", example]
    if not mac:
        env["LIBGL_ALWAYS_SOFTWARE"] = "1"
        cmd = ["xvfb-run", "-a", "-s", "-screen 0 1600x1000x24", *cmd]
    subprocess.run(cmd, check=True, timeout=180, env=env)
    print("Verified packaged Studio playback, seeking, recording exports and automatic pack discovery")


if __name__ == "__main__":
    if not __debug__ or platform.machine() != "x86_64" or sys.platform not in ("darwin", "linux"):
        raise SystemExit("Run on Intel macOS or Linux x86_64 with Python assertions enabled")
    with tempfile.TemporaryDirectory(prefix="Studio check ") as temp:
        prepare(Path(temp).resolve(), "macos" if sys.platform == "darwin" else "linux")

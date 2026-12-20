"""Package a native Studio preview on Linux or macOS. Requires Python 3.11+."""

import argparse
import hashlib
from pathlib import Path
import platform
import plistlib
import re
import shutil
import struct
import subprocess
import sys
import tarfile
import tempfile
import tomllib
import zipfile
import zlib


ROOT = Path(__file__).resolve().parents[1]
STUDIO = ROOT / "castle-telemetry-studio"
GUIDE = ROOT / "docs/desktop-preview.md"
NAME = "Castle Telemetry Studio"
EXECUTABLE = "castle-telemetry-studio"


def sha256(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def native_target(binary):
    # Prevent a cross-compiled or stale executable from getting a native label.
    arch = platform.machine().lower()
    arch = {"amd64": "x86_64", "aarch64": "arm64"}.get(arch, arch)
    with binary.open("rb") as stream:
        header = stream.read(20)
    if sys.platform == "linux" and arch == "x86_64":
        if header[:6] == b"\x7fELF\x02\x01" and header[18:] == b"\x3e\x00":
            return "linux", arch
    elif sys.platform == "darwin" and arch in ("arm64", "x86_64"):
        cpu = {"arm64": 0x0100000C, "x86_64": 0x01000007}[arch]
        if header[:8] == struct.pack("<II", 0xFEEDFACF, cpu):
            return "macos", arch
    else:
        raise ValueError(f"Unsupported build host: {sys.platform} {arch}")
    raise ValueError(f"Expected a native {sys.platform} {arch} executable at {binary}")


def studio_png(icon):
    """Centre the raw RGBA build icon on a transparent 128-pixel square."""
    raw = icon.read_bytes()
    size = 112 if len(raw) == 112 * 112 * 4 else 128
    if len(raw) != size * size * 4:
        raise ValueError("Expected a 112x112 or 128x128 RGBA icon")
    padding = (128 - size) // 2
    rows = bytearray(128 * 513)  # PNG filter byte (zero) and 128 RGBA pixels.
    for y in range(size):
        start = (y + padding) * 513 + 1 + padding * 4
        rows[start:start + size * 4] = raw[y * size * 4:(y + 1) * size * 4]

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    header = struct.pack(">IIBBBBB", 128, 128, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")


def write_notices(destination):
    licenses = sorted(p for p in (STUDIO / "third_party_licenses").rglob("*") if p.is_file())
    if not licenses:
        raise ValueError("Missing Studio dependency licenses")
    with destination.open("wb") as stream:
        stream.write(b"Castle Telemetry Studio\nGame and mod assets remain subject to their own terms.\n")
        for path in [STUDIO / "LICENSE", STUDIO / "THIRD_PARTY.md",
                     STUDIO / "tools/vendor/LICENSE.ethteck", *licenses]:
            stream.write(f"\n\n---- {path.relative_to(STUDIO).as_posix()} ----\n\n".encode())
            stream.write(path.read_bytes())


def make_app(payload, png, version):
    app = payload / f"{NAME}.app"
    contents = app / "Contents"
    resources = contents / "Resources"
    resources.mkdir(parents=True)
    # The ic07 element holds a 128x128 PNG in an Apple icon container.
    (resources / "Studio.icns").write_bytes(
        struct.pack(">4sI4sI", b"icns", len(png) + 16, b"ic07", len(png) + 8) + png
    )
    for name in ("NOTICES.txt", GUIDE.name):
        shutil.copyfile(payload / name, resources / name)
    (contents / "Info.plist").write_bytes(plistlib.dumps({
        "CFBundleName": NAME,
        "CFBundleDisplayName": NAME,
        "CFBundleExecutable": EXECUTABLE,
        "CFBundleIconFile": "Studio.icns",
        "CFBundleIdentifier": "com.github.JunkSphere.CastleTelemetryStudio",
        "CFBundleInfoDictionaryVersion": "6.0",
        "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": version,
        "CFBundleVersion": version,
        "NSHighResolutionCapable": True,
    }))
    subprocess.run(["/usr/bin/codesign", "--force", "--sign", "-", "--timestamp=none", app], check=True)
    subprocess.run(["/usr/bin/codesign", "--verify", "--strict", "--verbose=2", app], check=True)


def verify_archive(archive, payload, binary):
    """Check each file against the staged bytes, including the signed executable."""
    expected = {p.relative_to(payload).as_posix(): p for p in payload.rglob("*") if p.is_file()}

    def check(name, mode, stream):
        path = expected.pop(name)
        if bool(mode & 0o111) != (path == binary):
            raise ValueError(f"Unexpected executable permissions in {name}")
        if hashlib.file_digest(stream, "sha256").hexdigest() != sha256(path):
            raise ValueError(f"Archive content mismatch in {name}")

    if archive.suffix == ".zip":
        with zipfile.ZipFile(archive) as package:
            for item in package.infolist():
                if not item.is_dir():
                    with package.open(item) as stream:
                        check(item.filename, item.external_attr >> 16, stream)
    else:
        with tarfile.open(archive, "r:gz") as package:
            for item in package:
                if not item.isdir():
                    with package.extractfile(item) as stream:
                        check(item.name, item.mode, stream)
    if expected:
        raise ValueError(f"Archive missing files: {sorted(expected)}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--output", type=Path, default=Path("dist"))
    parser.add_argument("--example", type=Path, required=True, help="Synthetic recording from make_examples.py")
    parser.add_argument("--icon", type=Path, required=True, help="studio-home.rgba from the Studio build")
    args = parser.parse_args()

    with (STUDIO / "Cargo.toml").open("rb") as stream:
        version = tomllib.load(stream)["package"]["version"]
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        parser.error("Expected a numeric release version")
    if not args.example.match("synthetic-*.cctlog"):
        parser.error("Only synthetic example recordings may be packaged")
    system, arch = native_target(args.binary)
    png = studio_png(args.icon)
    suffix = "zip" if system == "macos" else "tar.gz"
    name = f"{EXECUTABLE}-v{version}-{system}-{arch}.{suffix}"
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output.resolve()) as work:
        archive = Path(work) / name
        payload = Path(work) / "payload"
        if system == "macos":
            folder = payload
            binary = folder / f"{NAME}.app/Contents/MacOS" / EXECUTABLE
        else:
            folder = payload / "Castle-Telemetry-Studio"
            binary = folder / EXECUTABLE
        binary.parent.mkdir(parents=True)
        shutil.copyfile(args.binary, binary)
        binary.chmod(0o755)
        (folder / "examples").mkdir()
        shutil.copyfile(args.example, folder / "examples" / args.example.name)
        shutil.copyfile(GUIDE, folder / GUIDE.name)
        write_notices(folder / "NOTICES.txt")
        if system == "macos":
            make_app(folder, png, version)
            subprocess.run(["/usr/bin/ditto", "-c", "-k", "--norsrc", payload, archive], check=True)
        else:
            (folder / "Studio.png").write_bytes(png)
            with tarfile.open(archive, "w:gz") as package:
                package.add(folder, arcname=folder.name)
        verify_archive(archive, payload, binary)
        checksum = Path(work) / f"{name}.sha256"
        checksum.write_text(f"{sha256(archive)}  {name}\n", encoding="ascii")
        archive.replace(args.output / name)
        checksum.replace(args.output / checksum.name)
        print(f"Verified {args.output / name} and wrote {checksum.name}")


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Install native Castle Telemetry Studio and official packs for this Linux user."""

import hashlib
import http.client
import json
import os
from pathlib import Path
import platform
import re
import shutil
import sys
import tarfile
import tempfile
import time
from urllib.error import HTTPError
from urllib.request import Request, urlopen
import zlib


REPO = "JunkSphere/castle-telemetry"
RELEASES = f"https://github.com/{REPO}/releases"
RELEASES_API = f"https://api.github.com/repos/{REPO}/releases"
PROGRAM = "castle-telemetry-studio"
BLOCK = 256 * 1024
# Only these exact previous and replacement bytes may share an installed name.
PACK_UPGRADES = {
    "castle-playback-troll-5.1.2.cctpack": (
        "fd06f402a36a0fd63384f2fcc08e3d98ecaeb6526f52f63176e4c05a9d051744",
        "7520a89834cb3a3c5c5698e8b70121e5d1ce3cb78bc6354aded3cce2b4790797",
    ),
}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def download(url, **headers):
    request = Request(url, headers={"User-Agent": "CastleTelemetry-Linux", **headers})
    for attempt in range(3):
        try:
            response = urlopen(request, timeout=90)
            if not response.url.startswith("https://"):
                response.close()
                raise ValueError("Expected an HTTPS download")
            return response
        except OSError as exc:
            if attempt == 2 or 400 <= getattr(exc, "code", 0) < 500:
                raise
            time.sleep(2 ** attempt)


def read_json(response, limit_mib):
    limit = limit_mib * 1024 * 1024
    data = response.read(limit + 1)
    require(len(data) <= limit, f"Release metadata exceeds {limit_mib} MiB")
    return json.loads(data)


def metadata(url):
    with download(url) as response:
        return read_json(response, 1)


def published_releases():
    # /latest excludes desktop previews. Check every page, even for backfilled tags.
    page = 1
    while True:
        try:
            with download(f"{RELEASES_API}?per_page=100&page={page}",
                          Accept="application/vnd.github+json") as response:
                releases = read_json(response, 16)
                more = 'rel="next"' in response.headers.get("Link", "")
        except HTTPError as error:
            if error.code in (403, 429):
                raise ValueError("GitHub blocked or rate-limited the Studio release check. "
                                 "Run the same command again later.") from error
            raise
        require(isinstance(releases, list), "Invalid GitHub release list")
        for release in releases:
            if release["draft"] is False and release["published_at"]:
                yield release
        if not more:
            break
        page += 1


def studio_release():
    newest = None
    for release in published_releases():
        tag = release["tag_name"]
        match = re.fullmatch(r"v([0-9]+\.[0-9]+\.[0-9]+)(?:-desktop\.([0-9]+))?", tag)
        if not match:
            continue
        version, revision = match.groups()
        name = f"{PROGRAM}-v{version}-linux-x86_64.tar.gz"
        # Prefer a stable build over desktop previews of the same version.
        rank = (tuple(map(int, version.split("."))), revision is None, int(revision or 0))
        for asset in release["assets"]:
            if asset["name"] == name and (newest is None or rank > newest[0]):
                newest = rank, version, f"{RELEASES}/download/{tag}/{name}", asset

    # Do not silently downgrade if the newest matching archive cannot be verified.
    require(newest is not None, "No published Linux x86-64 Studio archive found")
    _, version, url, asset = newest
    require(asset.get("state") == "uploaded" and asset.get("browser_download_url") == url,
            f"Invalid Linux Studio {version} release asset")
    digest = asset.get("digest") or ""
    require(re.fullmatch(r"sha256:[0-9a-f]{64}", digest),
            f"Missing or invalid SHA-256 for Linux Studio {version}")
    return version, url, digest.removeprefix("sha256:")


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(BLOCK), b""):
            digest.update(block)
    return digest.hexdigest()


def studio(folder):
    version, url, checksum = studio_release()
    archive = folder / "studio.tar.gz"
    print(f"Downloading native Linux Studio {version}…", flush=True)
    with download(url) as response, archive.open("wb") as output:
        shutil.copyfileobj(response, output, BLOCK)
    require(sha256(archive) == checksum, "Studio archive failed its checksum")
    with tarfile.open(archive, "r:gz") as bundle:
        for name in (PROGRAM, "Studio.png", "NOTICES.txt"):
            member = bundle.getmember(f"Castle-Telemetry-Studio/{name}")
            require(member.isfile(), f"Unexpected archive entry for {name}")
            with bundle.extractfile(member) as source, (folder / name).open("wb") as output:
                shutil.copyfileobj(source, output)
    (folder / PROGRAM).chmod(0o755)


def pack_index():
    # Match the published ZIP to the pack checksums committed at its release tag.
    index = metadata(f"{RELEASES}/latest/download/castle-telemetry-installed.json")
    version = index["version"]
    require(index["schema"] == 1 and re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version),
            "Unsupported release index")
    expected = metadata(f"https://raw.githubusercontent.com/{REPO}/v{version}/build-dependencies/packs.json")
    packs = [item for item in index["files"] if item["kind"] == "pack"]
    require(packs and len(packs) == len(expected), "Incomplete pack index")
    for entry in packs:
        name = entry["name"]
        require(re.fullmatch(r"castle-[A-Za-z0-9_.-]+\.cctpack", name)
                and ".." not in name and re.fullmatch("[0-9a-f]{64}", entry["sha256"])
                and expected.pop(name, None) == entry["sha256"], f"Unexpected pack {name!r}")
        start, count = entry["offset"], entry["compressed"]
        require(start >= 0 and count > 0 and start + count <= index["zip_size"]
                and entry["size"] > 0, f"Invalid archive range for {name}")
    return index, packs


def unpack(stream, entry, output):
    remaining = entry["compressed"]
    decoder = zlib.decompressobj(-15)
    with output.open("xb") as target:
        while remaining:
            block = stream.read(min(remaining, BLOCK))
            require(block, f"Incomplete download for {output.name}")
            remaining -= len(block)
            data = decoder.decompress(block, entry["size"] - target.tell() + 1)
            require(target.tell() + len(data) <= entry["size"], "Pack exceeds declared size")
            target.write(data)
        require(decoder.eof and not decoder.unused_data and target.tell() == entry["size"],
                f"Invalid pack data for {output.name}")
    require(sha256(output) == entry["sha256"], f"Checksum failed for {output.name}")


def fetch_packs(index, missing, folder):
    # Only request compressed pack data. Never unpack Windows programs or plugins.
    url = f"{RELEASES}/download/v{index['version']}/castle-telemetry-windows.zip"
    archive = folder / "fallback.zip"
    for number, entry in enumerate(missing, 1):
        output = folder / entry["name"]
        print(f"[{number}/{len(missing)}] {output.name}", flush=True)
        start = entry["offset"]
        end = start + entry["compressed"] - 1
        if not archive.exists():
            with download(url, Range=f"bytes={start}-{end}") as response:
                if response.status == 206:
                    require(response.headers.get("Content-Range") ==
                            f"bytes {start}-{end}/{index['zip_size']}", "Incorrect pack range")
                    unpack(response, entry, output)
                    continue
                require(response.status == 200, "Could not download the requested pack")
                print("Server returned the complete ZIP. Checking it once…", flush=True)
                with archive.open("xb") as target:
                    while block := response.read(BLOCK):
                        require(target.tell() + len(block) <= index["zip_size"], "Unexpected ZIP size")
                        target.write(block)
                require(archive.stat().st_size == index["zip_size"] and
                        sha256(archive) == index["zip_sha256"], "Archive checksum failed")
        with archive.open("rb") as stream:
            stream.seek(start)
            unpack(stream, entry, output)


def install_packs(index, packs, directory):
    require(not directory.is_symlink(), f"Select the real resource pack folder instead of {directory}")
    directory.mkdir(parents=True, exist_ok=True)
    missing = []
    upgrades = {}
    for entry in packs:
        path = directory / entry["name"]
        conflict = f"Different file at {path}. Move it aside before retrying."
        require(not path.is_symlink(), conflict)
        if path.exists():
            require(path.is_file(), conflict)
            current = sha256(path)
            if current == entry["sha256"]:
                continue
            require(PACK_UPGRADES.get(path.name) == (current, entry["sha256"]), conflict)
            upgrades[path.name] = current
        missing.append(entry)
    if missing:
        with tempfile.TemporaryDirectory(dir=directory) as work:
            folder = Path(work)
            fetch_packs(index, missing, folder)
            for entry in missing:
                name = entry["name"]
                path = directory / name
                if name in upgrades:
                    # Downloads can take minutes. Recheck before replacing the old pack.
                    require(not path.is_symlink() and path.is_file() and sha256(path) == upgrades[name],
                            f"Pack changed during download: {path}. Check it before retrying.")
                    (folder / name).replace(path)
                else:
                    os.link(folder / name, path)
    print(f"{len(packs)} official packs verified for {index['version']} ({len(missing)} new).")


def desktop_entry(app):
    # The desktop Exec field has both string escapes and argument quoting.
    exe = str(app / PROGRAM).replace("%", "%%")
    exe = re.sub(r'(["`$\\])', r'\\\1', exe).replace("\\", "\\\\")
    icon = str(app / "Studio.png").replace("\\", "\\\\")
    return ("[Desktop Entry]\nType=Application\nName=Castle Telemetry Studio\n"
            f'Exec="{exe}" %f\nIcon={icon}\nTerminal=false\nCategories=Game;\n')


def main():
    require(sys.platform == "linux" and platform.machine() in ("x86_64", "amd64"),
            "This installer requires x86-64 Linux.")
    home = Path.home()
    data = Path(os.environ.get("XDG_DATA_HOME") or home / ".local/share")
    base = data / "castletelemetrystudio"
    app = base / "linux-studio"
    packs = Path(os.environ.get("CT_PACK_DIR") or base / "resource_packs")
    launcher = home / ".local/bin" / PROGRAM
    desktop = data / "applications" / f"{PROGRAM}.desktop"
    for path in (home, data, packs):
        require(path.is_absolute() and path.name and ".." not in path.parts
                and not any(ch in str(path) for ch in "\r\n"), f"Invalid folder {path!r}")
    if launcher.exists() or launcher.is_symlink():
        require(launcher.is_symlink() and launcher.readlink() == app / PROGRAM,
                f"A different launcher exists at {launcher}. Move it aside before retrying.")
    require(not app.is_symlink() and (not app.exists() or (app / ".managed").is_file()),
            f"Unrecognised Studio folder {app}")
    require(not desktop.is_symlink() and (not desktop.exists() or
            desktop.read_text(encoding="utf-8") == desktop_entry(app)),
            f"Different desktop entry at {desktop}")
    index, entries = pack_index()
    base.mkdir(parents=True, exist_ok=True)
    launcher.parent.mkdir(parents=True, exist_ok=True)
    desktop.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=base) as work:
        stage = Path(work)
        studio(stage)
        install_packs(index, entries, packs)
        app.mkdir(exist_ok=True)
        if not (app / ".managed").exists():
            (app / ".managed").touch(exist_ok=False)
        for name in ("Studio.png", "NOTICES.txt", PROGRAM):
            (stage / name).replace(app / name)
    if not launcher.is_symlink():
        launcher.symlink_to(app / PROGRAM)
    if not desktop.exists():
        with desktop.open("x", encoding="utf-8") as output:
            output.write(desktop_entry(app))
    print("Open Castle Telemetry Studio from Applications or run ~/.local/bin/castle-telemetry-studio")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, TypeError, http.client.HTTPException,
            zlib.error, tarfile.TarError) as error:
        sys.exit(f"Installation failed: {error}")

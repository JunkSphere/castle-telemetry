"""Build a single Windows setup executable from the checked portable payload.

Run on Windows with Python 3.11+ and Inno Setup 6, e.g.
    python build-dependencies/build_installer.py 0.9.4 releases/0.9.4
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import tempfile
import time
import urllib.error
import urllib.request
import zipfile

from update_index import LOADER_SHA256, OPTIONAL, verify_optional

ROOT = Path(__file__).resolve().parents[1]
ZIP = "castle-telemetry-windows.zip"
SETUP = "castle-telemetry-setup.exe"


def sha256(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def stage(version, assets, payload):
    """Accept only this release's exact files. The loader is deliberately outside the update index."""
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
        raise ValueError("Expected a stable release version")
    archive = assets / ZIP
    index = assets / "castle-telemetry-installed.json"
    if not index.exists():
        # Local builds retain the original name until the ZIP range test has run.
        index = assets / "castle-telemetry-update.json"
    release = json.loads(index.read_text(encoding="utf-8"))
    if (release["schema"] != 1 or release["version"] != version
            or release["zip_size"] != archive.stat().st_size
            or release["zip_sha256"] != sha256(archive)):
        raise ValueError("The ZIP, version and update index do not match")
    pins = json.loads((ROOT / "build-dependencies/packs.json").read_text(encoding="utf-8"))
    if not pins or any(not re.fullmatch(r"castle-[A-Za-z0-9_.-]+\.cctpack", p)
                       or ".." in p for p in pins):
        raise ValueError("Invalid release pack pins")
    required = {
        f"castle-telemetry-studio-v{version}.exe": "studio",
        f"plugins/castle-telemetry-v{version}.dll": "dll",
        f"plugins/castle-telemetry-art-v{version}.exe": "helper",
        "NOTICES.txt": "notices",
        **{"resource_packs/" + p: "pack" for p in pins},
    }
    items = {item["name"]: item for item in release["files"]}
    if len(items) != len(required) or len(release["files"]) != len(items):
        raise ValueError("Wrong number of indexed binaries, notices or packs")
    with zipfile.ZipFile(archive) as z:
        expected = set(required) | OPTIONAL
        if len(z.infolist()) != len(expected) or set(z.namelist()) != expected:
            raise ValueError("Unexpected or missing Windows ZIP member")
        for entry in z.infolist():
            name = entry.filename
            dst = payload / name
            dst.parent.mkdir(parents=True, exist_ok=True)
            if name in OPTIONAL:
                verify_optional(z, entry)
            else:
                item = items[dst.name]
                if item["kind"] != required[name] or entry.file_size != item["size"]:
                    raise ValueError(f"Bad entry in release index: {name}")
                if item["kind"] == "pack" and item["sha256"] != pins[dst.name]:
                    raise ValueError(f"Unexpected resource pack: {name}")
            with z.open(entry) as src, dst.open("xb") as out:
                shutil.copyfileobj(src, out, 1024 * 1024)
            if name not in OPTIONAL and sha256(dst) != item["sha256"]:
                raise ValueError(f"Damaged payload: {name}")
    if sha256(payload / "cc-plugins/dinput8.dll") != LOADER_SHA256:
        raise ValueError("Wrong loader after extraction")
    shutil.copyfile(ROOT / "castle-telemetry/castle-telemetry.ini", payload / "castle-telemetry.ini")


def language_file(payload):
    # These official translations are missing in some Windows compiler bundles.
    source = "https://raw.githubusercontent.com/jrsoftware/issrc/dc47b555e51186bc4652ca88bbba6dfc04435b43/Files/Languages/"
    pins = {
        "ChineseSimplified.isl": "e0b0b350e2245f3c5e65586dfe43d574f6e7f06f2261149aba284954b3fc9a8d",
        "ChineseTraditional.isl": "031684fc769259291fd563338b5abe20b7753c88ab5a2976b83a80788deb8455",
        "Japanese.isl": "4b5b3343eaf1a04c768979e92648e9080b2d0888f187c7a4300cc7ac89b2fc22",
        "Korean.isl": "53bc596325fa967cfc9321a3e95fdcabe209735e2c9d88f05325dad313ebb5cb",
    }
    for name, expected in pins.items():
        # The translation host occasionally returns 503 during release builds.
        # Retry transient gateway errors, keeping the exact same pinned source.
        for attempt in range(5):
            try:
                with urllib.request.urlopen(source + name, timeout=60) as response:
                    data = response.read(128 * 1024)
                break
            except urllib.error.HTTPError as error:
                if error.code not in (502, 503, 504) or attempt == 4:
                    raise
                time.sleep(2 ** (attempt + 1))
        if hashlib.sha256(data).hexdigest() != expected:
            raise ValueError(f"Unexpected Inno Setup translation for {name}")
        (payload / name).write_bytes(data)


def previous_plugins(version, output, history=None):
    """Only retire exact recorder/helper pairs published by this project.

    Local builds have the reviewed pins. Release CI additionally supplies
    public GitHub release metadata, including later 0.8 and installed versions.
    """
    def number(text):
        return tuple(map(int, text.split(".")))

    checked = (ROOT / "installer/legacy-plugins.txt").read_text(encoding="ascii")
    lines = checked.splitlines()
    for release in history or []:
        tag = release["tag_name"]
        if release["draft"] or release["prerelease"] or not re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", tag):
            continue
        v = tag[1:]
        if not (0, 8, 1) < number(v) < number(version):
            continue
        index = "castle-telemetry-installed.json" if number(v) >= (0, 9, 0) else "castle-telemetry-update.json"
        assets = {a["name"]: a for a in release["assets"]}
        meta = assets[index]
        if not 0 < meta["size"] <= 1024 * 1024:
            raise ValueError(f"Invalid release index size for {tag}")
        url = f"https://github.com/JunkSphere/castle-telemetry/releases/download/{tag}/{index}"
        with urllib.request.urlopen(url, timeout=60) as response:
            data = response.read(meta["size"] + 1)
        if len(data) != meta["size"] or "sha256:" + hashlib.sha256(data).hexdigest() != meta["digest"]:
            raise ValueError(f"Incorrect release index digest for {tag}")
        doc = json.loads(data)
        if (doc["version"] != v or doc["schema"] != 1
                or doc["zip_size"] != assets[ZIP]["size"]
                or "sha256:" + doc["zip_sha256"] != assets[ZIP]["digest"]):
            raise ValueError(f"Release index and ZIP disagree for {tag}")
        for kind, name in (("dll", f"castle-telemetry-v{v}.dll"), ("helper", f"castle-telemetry-art-v{v}.exe")):
            matches = [f for f in doc["files"] if f["kind"] == kind]
            if (len(matches) != 1 or matches[0]["name"] != name
                    or not re.fullmatch("[a-f0-9]{64}", matches[0]["sha256"])):
                raise ValueError(f"Missing or invalid {name} in published index")
            lines.append(name + " " + matches[0]["sha256"])
    output.write_text("\n".join(lines) + "\n", encoding="ascii", newline="\n")


def compiler():
    for key in ("ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"):
        if folder := os.environ.get(key):
            candidate = Path(folder) / "Inno Setup 6/ISCC.exe"
            if candidate.is_file():
                return str(candidate)
    if tool := shutil.which("ISCC.exe"):
        return tool
    raise FileNotFoundError("Install Inno Setup 6 or add ISCC.exe to PATH")


def icon_bytes(group, read_image):
    """Turn RT_GROUP_ICON's 14-byte entries into ICO entries with file offsets."""
    if len(group) < 6 or group[:4] != b"\x00\x00\x01\x00":
        raise ValueError("Invalid Windows icon group")
    count, = struct.unpack_from("<H", group, 4)
    if not 1 <= count <= 64 or len(group) < 6 + 14 * count:
        raise ValueError("Invalid Windows icon directory")
    directory = bytearray(group[:6])
    images = bytearray()
    for i in range(count):
        pos = 6 + 14 * i
        size, resource_id = struct.unpack_from("<IH", group, pos + 8)
        image = read_image(resource_id)
        if not size or len(image) != size:
            raise ValueError(f"Invalid icon image size for resource {resource_id}")
        directory.extend(group[pos:pos + 12])
        directory.extend(struct.pack("<I", 6 + count * 16 + len(images)))
        images.extend(image)
    return bytes(directory + images)


def executable_icon(path, *, setup=False):
    return executable_resource(path, setup=setup)


def executable_resource(path, *, setup=False, version=False):
    """Read the outer PE resource, excluding any packaged helper executable."""
    import ctypes as ct
    from ctypes.wintypes import BOOL, DWORD, HANDLE, LPCWSTR

    kernel = ct.WinDLL("kernel32", use_last_error=True)
    enum_name = ct.WINFUNCTYPE(BOOL, HANDLE, ct.c_void_p, ct.c_void_p, ct.c_ssize_t)

    def bind(name, result, *args):
        function = getattr(kernel, name)
        function.argtypes = args
        function.restype = result
        return function

    load = bind("LoadLibraryExW", HANDLE, LPCWSTR, HANDLE, DWORD)
    release = bind("FreeLibrary", BOOL, HANDLE)
    names = bind("EnumResourceNamesW", BOOL, HANDLE, ct.c_void_p, enum_name, ct.c_ssize_t)
    find = bind("FindResourceW", HANDLE, HANDLE, ct.c_void_p, ct.c_void_p)
    size_of = bind("SizeofResource", DWORD, HANDLE, HANDLE)
    load_resource = bind("LoadResource", HANDLE, HANDLE, HANDLE)
    lock = bind("LockResource", ct.c_void_p, HANDLE)

    # LOAD_LIBRARY_AS_DATAFILE_EXCLUSIVE: never execute code or load imports.
    module = load(str(path.resolve(strict=True)), None, 0x40)
    if not module:
        raise ct.WinError(ct.get_last_error())
    try:
        def read(kind, name):
            resource = find(module, LPCWSTR(name) if isinstance(name, str) else name, kind)
            if not resource:
                raise ct.WinError(ct.get_last_error())
            size = size_of(module, resource)
            if not 0 < size <= 1024 * 1024:
                raise ValueError(f"Unexpected PE resource size in {path.name}")
            handle = load_resource(module, resource)
            address = lock(handle) if handle else None
            if not address:
                raise ct.WinError(ct.get_last_error())
            return ct.string_at(address, size)

        if version:
            return read(16, 1)  # RT_VERSION
        # Inno can use a named group. Copy the name before returning from the callback.
        groups = []

        @enum_name
        def collect(_module, _kind, name, _param):
            groups.append(name if not name or name <= 0xffff else ct.wstring_at(name))
            return True

        if setup and (not names(module, 14, collect, 0) or not groups):
            raise ValueError(f"No Setup icon in {path.name}")
        group = read(14, groups[0] if setup else 1)  # RT_GROUP_ICON
        return icon_bytes(group, lambda index: read(3, index))  # RT_ICON
    finally:
        release(module)


def stage_icon(version, payload):
    studio = payload / f"castle-telemetry-studio-v{version}.exe"
    (payload / "studio.ico").write_bytes(executable_icon(studio))


def smoke_test(version, exe, payload, verify_choices=False):
    """Exercise the real executable on a disposable Windows runner, including per-user state."""
    if os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted":
        raise RuntimeError("Use --smoke-test only on a disposable GitHub-hosted Windows runner")
    if executable_icon(exe, setup=True) != (payload / "studio.ico").read_bytes():
        raise ValueError("Setup and Studio must contain the same icon images at every size")
    actual_version = subprocess.check_output([
        "pwsh", "-NoProfile", "-Command",
        "$v = [System.Diagnostics.FileVersionInfo]::GetVersionInfo($env:CT_SETUP); "
        "($v.FileMajorPart, $v.FileMinorPart, $v.FileBuildPart, $v.FilePrivatePart) -join '.'",
    ], env={**os.environ, "CT_SETUP": str(exe.resolve())}, text=True).strip()
    if actual_version != f"{version}.0":
        raise ValueError(f"Incorrect Windows installer version {actual_version}, expected {version}.0")
    small_package = Path(exe).stat().st_size < 128 * 1024 * 1024
    folder = payload.parent / "Setup test"
    app = folder / "Studio"
    game = folder / "CastleCrashers"
    packs = folder / "Custom packs"
    logs = folder / "Player recordings"
    cache = folder / "Art cache"
    plugins = game / "plugins"
    # A stock game has neither a plugins directory nor a cc-plugins loader.
    game.mkdir(parents=True)
    (game / "castle.exe").write_bytes(b"Game placeholder")
    quiet = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]

    def fresh_install(studio_dir, game_dir, tasks):
        return [exe, *quiet, "/LANG=enGB", f"/DIR={studio_dir}", f"/CTGame={game_dir}",
                f"/CTPacks={packs}", f"/CTRecordings={logs}", f"/CTCache={cache}",
                *([f"/TASKS={tasks}"] if tasks is not None else [])]

    # Exercise the actual defaults. No /TASKS means a fresh game must get
    # the loader, recorder, matching helper and file associations.
    install = fresh_install(app, game, None)
    studio = "castle-telemetry-studio.exe"
    plugin = "castle-telemetry.dll"
    helper = "castle-telemetry-art.exe"
    source_plugin = payload / "plugins" / f"castle-telemetry-v{version}.dll"
    source_helper = payload / "plugins" / f"castle-telemetry-art-v{version}.exe"
    loader = game / "dinput8.dll"
    managed = {
        app / studio: payload / f"castle-telemetry-studio-v{version}.exe",
        game / "CastleTelemetry" / helper: source_helper,
        plugins / plugin: source_plugin,
        **{packs / p.name: p for p in (payload / "resource_packs").glob("*.cctpack")},
    }

    def check_associations(installed):
        import winreg

        def read(path, name=""):
            try:
                with winreg.OpenKey(winreg.HKEY_CURRENT_USER, path) as key:
                    return winreg.QueryValueEx(key, name)[0]
            except FileNotFoundError:
                return None

        capabilities = r"Software\CastleTelemetryStudio\Capabilities"
        assert read(r"Software\RegisteredApplications", "CastleTelemetryStudio") == (
            capabilities if installed else None)
        for ext, kind in [(".cctlog", "Log"), (".cctdemo", "Demo"), (".cctpart", "Part")]:
            prog = f"CastleTelemetryStudio.{kind}"
            assert read(capabilities + r"\FileAssociations", ext) == (prog if installed else None)
            assert read(fr"Software\Classes\{ext}\OpenWithProgids", prog) == ("" if installed else None)
            assert read(fr"Software\Classes\{prog}\shell\open\command") == (
                f'"{app / studio}" "%1"' if installed else None)

    def check_search_icon(settings, colours):
        # Read the persisted Start entry after configure-install has exited.
        script = r"""
        $ErrorActionPreference = 'Stop'
        $file = Join-Path ([Environment]::GetFolderPath('Programs')) 'Castle Telemetry Studio.lnk'
        if (!(Test-Path -LiteralPath $file)) { throw 'Missing Studio Start menu entry' }
        (New-Object -ComObject WScript.Shell).CreateShortcut($file).IconLocation
        """
        result = subprocess.run(["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", script],
                                capture_output=True, text=True, check=True, timeout=30)
        location, index = result.stdout.strip().rsplit(",", 1)
        icon = Path(location.strip('"'))
        assert int(index) == 0 and icon.parent.samefile(settings.parent / "studio-icons")
        assert icon.name == f"studio-{sha256(icon)[:12]}.ico"
        data = icon.read_bytes()
        for n in range(struct.unpack_from("<H", data, 4)[0]):
            side, offset = struct.unpack_from("<B11xI", data, 6 + n * 16)
            pixels = data[offset + 40:offset + 40 + side * side * 4]
            for rgb in colours:
                assert bytes([*reversed(rgb), 255]) in pixels, "Wrong Windows Search icon colours"
        return icon

    def check_install():
        check_associations(True)
        for path, expected in managed.items():
            if not path.is_file() or sha256(path) != sha256(expected):
                raise ValueError(f"Missing or incorrect installed file: {path.name}")
        if not (plugins / "castle-telemetry.ini").is_file():
            raise ValueError("Setup did not install the recorder INI")
        if (plugins / helper).exists():
            raise ValueError("The artwork helper was left in plugins")

    def configuration_log(path):
        if not path.is_file():
            return "No Setup log"
        return " | ".join(line for line in path.read_text(encoding="utf-8-sig", errors="replace").splitlines()
                          if "Studio configure-install" in line) or "Setup never called Studio"

    def check_mode(ini, mode):
        settings = ini.read_text(encoding="utf-8-sig").splitlines()
        demo = int(mode != "log")
        expected = {f"demo={demo}", f"compact_timing={int(mode == 'reduced-demo')}",
                    f"rng_enabled={1 - demo}", f"intra_tick={1 - demo}",
                    f"all_attributes={1 - demo}", f"resistances={demo}"}
        if missing := expected.difference(settings):
            raise ValueError(f"Incorrect {mode} profile in {ini}. Missing {sorted(missing)}")

    if small_package:
        # A matching name alone does not make a pre-existing file ours.
        plugins.mkdir()
        foreign = plugins / plugin
        foreign.write_bytes(b"Unrelated DLL")
        result = subprocess.run(install, timeout=600)
        if not result.returncode or foreign.read_bytes() != b"Unrelated DLL" or (app / studio).exists():
            raise ValueError("Setup did not stop before replacing an unowned game component")
        foreign.unlink()
        plugins.rmdir()

    first_log = folder / "first install.log"
    result = subprocess.run([*install, f"/LOG={first_log}"], timeout=600)
    if result.returncode:
        raise ValueError(f"Setup exited with {result.returncode}: {configuration_log(first_log)}")
    check_install()
    if small_package and (probe := os.environ.get("CT_PATCH_LAYOUT_TEST")):
        result = subprocess.run([probe, "--ignored", "--exact", "update::tests::installed_windows_layout"],
                                env={**os.environ, "CT_TEST_INSTALL": str(folder)},
                                check=True, timeout=120, stdout=subprocess.PIPE, text=True)
        print(result.stdout)
        if "1 passed" not in result.stdout:
            raise ValueError("The installed update layout was not tested")
    if verify_choices:
        config = plugins / "castle-telemetry.ini"
        check_mode(config, "log")
        settings = Path(os.environ["APPDATA"]) / "CastleCrashersCommunity/CastleTelemetryStudio/config/settings.json"
        preferences = json.loads(settings.read_bytes())
        if preferences["limit"] != 20_971_520:
            raise ValueError("Fresh installation did not use the 20 MiB split limit")
        if preferences["player_inputs"] is not True:
            raise ValueError("Fresh installation hid player inputs")
        preferences["player_inputs"] = False
        preferences["limit"] = 19_000_000
        ui = preferences["ui"]
        initial_icon = check_search_icon(settings, [ui["accent"], ui["panel"]])
        ui.update(custom=True, accent=[229, 122, 49], panel=[42, 18, 72])
        settings.write_text(json.dumps(preferences), encoding="utf-8")
        config.write_bytes(config.read_bytes() + b"\r\n; user preference\r\n")
        before = config.read_bytes()
    if sha256(loader) != LOADER_SHA256:
        raise ValueError("Setup did not install the pinned cc-plugins loader")

    # Model a shared loader replaced independently, and files never owned by Setup.
    keep = [loader, app / "notes.txt", plugins / "other.dll", packs / "custom.cctpack",
            cache / "user.txt", logs / "gameplay.cctlog"]
    for path in keep:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(b"Keep this file")
    if small_package:
        # Simulate a subsequent patch with a newer file version. Setup must
        # refuse to overwrite it even though its own saved version is unchanged.
        major, minor, patch = map(int, version.split("."))
        header = struct.pack("<4I", 0xFEEF04BD, 0x10000, (major << 16) | minor, patch << 16)
        newer = struct.pack("<4I", 0xFEEF04BD, 0x10000, (major << 16) | minor, (patch + 1) << 16)
        original = (app / studio).read_bytes()
        # A bundled installer can have the same version. Only change the
        # version resource of the outer Studio executable for this test.
        resource = executable_resource(app / studio, version=True)
        if resource.count(header) != 1 or original.count(resource) != 1:
            raise ValueError("Expected one Studio VS_FIXEDFILEINFO record")
        updated = original.replace(resource, resource.replace(header, newer))
        (app / studio).write_bytes(updated)
        result = subprocess.run([*install, "/CTRepair"], timeout=600)
        if not result.returncode or (app / studio).read_bytes() != updated:
            raise ValueError("Old Setup did not protect a more recent Studio patch")
    (app / studio).write_bytes(b"Damaged application")
    (plugins / plugin).unlink()
    subprocess.run([*install, "/CTRepair"], check=True, timeout=600)
    check_install()
    if verify_choices:
        assert check_search_icon(settings, [ui["accent"], ui["panel"]]) != initial_icon
        print("Verified Windows Search uses the saved palette after Studio exits")
        # The updater can leave all previously installed game components alone.
        installed = plugins / plugin
        original_dll = installed.read_bytes()
        installed.write_bytes(b"External recorder change")
        subprocess.run([*install, "/CTSkipPlugins=1"], check=True, timeout=600)
        if installed.read_bytes() != b"External recorder change":
            raise ValueError("Setup ignored the plugin opt-out")
        if small_package:
            # Reopening Setup must still find the game after a repair and a
            # Studio-only update have both rewritten the uninstall registry key.
            installed.unlink()
            subprocess.run([exe, *quiet, "/LANG=enGB", "/CTRepair"], check=True, timeout=600)
            check_install()
        else:
            installed.write_bytes(original_dll)
    if verify_choices and (config.read_bytes() != before or json.loads(settings.read_bytes()) != preferences):
        raise ValueError("Repair reset the player profile")
    if any(p.read_bytes() != b"Keep this file" for p in keep):
        raise ValueError("Repair changed a shared or player-owned file")
    subprocess.run([app / "unins000.exe", *quiet], check=True, timeout=300)
    check_associations(False)
    if any(p.exists() for p in managed) or (plugins / "castle-telemetry.ini").exists():
        raise ValueError("Uninstall left managed application files")
    if any(p.read_bytes() != b"Keep this file" for p in keep):
        raise ValueError("Uninstall changed a shared or player-owned file")
    print("Verified installation, loader hash, repair and uninstall in a throwaway game folder")

    if not verify_choices:
        return

    # Each new installation needs a different app directory. Uninstall can
    # finish cleaning up its EXE asynchronously. Reuse the large pack folder.
    viewer = folder / "Viewer"
    stock = folder / "Stock game"
    stock.mkdir()
    (stock / "castle.exe").write_bytes(b"Game placeholder")
    local = Path(os.environ["LOCALAPPDATA"]) / "CastleTelemetryStudio"
    redirect = local / "recorder-folders.txt"
    viewer_setup = fresh_install(viewer, stock, "associations")
    subprocess.run(viewer_setup, check=True, timeout=600)
    if set(stock.iterdir()) != {stock / "castle.exe"} or redirect.exists():
        raise ValueError("Viewer-only setup changed the game or left a recorder redirect")

    # Run two extra maintenance passes with the small CI package. Avoid
    # extracting another two full copies of the official packs in release CI.
    repair_viewer = [exe, *quiet, "/LANG=enGB", f"/DIR={viewer}"]
    if small_package:
        subprocess.run([*repair_viewer, f"/CTGame={stock}"], check=True, timeout=600)
        if set(stock.iterdir()) != {stock / "castle.exe"} or redirect.exists():
            raise ValueError("Repair added the recorder without permission")
        # A directory in place of a settings file makes configure-install
        # reject the repair. The silent caller must see that failure.
        blocked = local / "update-studio.json"
        blocked.mkdir()
        failure_log = folder / "rejected repair.log"
        try:
            result = subprocess.run([*repair_viewer, f"/LOG={failure_log}"], timeout=600)
            status = configuration_log(failure_log)
            if not result.returncode or "Studio configure-install failed" not in status:
                raise ValueError(f"Unexpected result for failed repair: {result.returncode}, {status}")
        finally:
            blocked.rmdir()

    shared = stock / "dinput8.dll"
    shared.write_bytes(b"Existing game loader")
    installation = (local / "installation.json").read_bytes()
    subprocess.run([*repair_viewer, "/CTAddRecorder=1", f"/CTGame={stock}", "/CTMode=reduced-demo"],
                   check=True, timeout=600)
    if (local / "installation.json").read_bytes() != installation:
        raise ValueError("Adding the recorder changed the Studio installation settings")
    if list(map(Path, redirect.read_text(encoding="utf-8-sig").splitlines())) != [stock / "plugins", logs]:
        raise ValueError("Adding the recorder did not retain the viewer recording folder")
    recorder = stock / "plugins" / plugin
    ini = stock / "plugins/castle-telemetry.ini"
    check_mode(ini, "reduced-demo")
    if (sha256(recorder) != sha256(source_plugin)
            or sha256(stock / "CastleTelemetry" / helper) != sha256(source_helper)
            or shared.read_bytes() != b"Existing game loader"):
        raise ValueError("Could not add the recorder and keep the existing loader")
    if small_package:
        recorder.unlink()
        ini.write_bytes(ini.read_bytes() + b"\r\n; user preference\r\n")
        before = ini.read_bytes()
        subprocess.run(repair_viewer, check=True, timeout=600)
        if sha256(recorder) != sha256(source_plugin) or ini.read_bytes() != before:
            raise ValueError("Maintenance did not remember the added recorder and preserve its settings")
    subprocess.run([viewer / "unins000.exe", *quiet], check=True, timeout=300)
    if shared.read_bytes() != b"Existing game loader" or recorder.exists():
        raise ValueError("Uninstall did not preserve the shared loader or remove the added recorder")
    print("Verified viewer-only setup, adding a recorder, and preserving a shared loader")

    opt_out = folder / "No loader"
    clean = folder / "No loader game"
    clean.mkdir()
    (clean / "castle.exe").write_bytes(b"Game placeholder")
    command = fresh_install(opt_out, clean, r"*recorder,!recorder\loader")
    subprocess.run([*command, "/CTMode=demo"], check=True, timeout=600)
    check_mode(clean / "plugins/castle-telemetry.ini", "demo")
    if (clean / "dinput8.dll").exists() or not (clean / "plugins" / plugin).is_file():
        raise ValueError("The loader opt-out must still install the recorder")
    subprocess.run([opt_out / "unins000.exe", *quiet], check=True, timeout=300)
    print("Verified recorder installation with the loader explicitly disabled")

    if small_package:
        issue_001_uninstall(exe, folder, quiet, studio, payload)


def issue_001_uninstall(exe, folder, quiet, studio, payload):
    """001. Exercise retention, selective deletion and same-directory reinstall."""
    import time
    import winreg

    if os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted" or os.name != "nt":
        raise RuntimeError("001 needs a disposable GitHub-hosted Windows runner")
    root = folder / "001 uninstall"
    app = root / "Studio"
    game = root / "Game"
    logs = game / "telemetry-logs"
    cache = root / "Player cache" / "artwork-cache"
    local = Path(os.environ["LOCALAPPDATA"]) / "CastleTelemetryStudio"
    profile = Path(os.environ["APPDATA"]) / "CastleCrashersCommunity" / "CastleTelemetryStudio" / "config"
    game.mkdir(parents=True)
    (game / "castle.exe").write_bytes(b"Mock game")
    (game / "dinput8.dll").write_bytes(b"Other loader")
    install = [exe, *quiet, "/LANG=enGB", f"/DIR={app}", f"/CTGame={game}",
               f"/CTCache={cache}", f"/CTRecordings={logs}"]
    captures = {
        logs / "run.cctlog": b"CCTLOG01\x01\0\0\0\x10\0\0\0",
        logs / "match.CCTDEMO": b"CCTLOG02\x02\0\0\0\x10\0\0\0",
        logs / "part.cctpart": b"CCTPART1\x01\0\0\0\x80\0\0\0",
    }
    keep = [logs / "personal.jsonl", logs / "notes.txt", logs / "not-a-recording.cctdemo",
            logs / "nested" / "unrelated.cctlog", cache.parent / "other.txt"]
    generated = cache / ("studio-art-" + "a" * 64 + ".ctcache")

    def installed():
        subprocess.run(install, check=True, timeout=600)
        assert (app / studio).is_file() and (app / "resource_packs").is_dir()
        assert (game / "plugins" / "castle-telemetry.ini").is_file()
        assert (profile / "settings.json").is_file()
        preferred = json.loads((profile / "recording-folders.json").read_bytes())["preferred"]
        assert Path(preferred) == logs, "001: reinstall must use the preserved recordings"
        assert cache.is_dir()
        generated.write_bytes(b"disposable art")
        (profile / "dialog-history.json").write_bytes(b"{}")
        (profile / "studio-icons").mkdir(exist_ok=True)
        generated_icon = "studio-" + hashlib.sha256(b"icon").hexdigest()[:12] + ".ico"
        (profile / "studio-icons" / generated_icon).write_bytes(b"icon")

    def removed(*args):
        subprocess.run([app / "unins000.exe", *quiet, *args], check=True, timeout=300)
        # Inno's second process retires the original uninstaller after it exits.
        until = time.monotonic() + 20
        while app.exists() and time.monotonic() < until:
            time.sleep(.2)
        assert not app.exists(), "001: empty install directory would trigger the reinstall warning"
        assert not generated.exists() and not cache.exists()
        assert not (game / "CastleTelemetry").exists() and not (game / "plugins").exists()
        assert (game / "dinput8.dll").read_bytes() == b"Other loader"
        assert not local.exists() and not profile.exists(), "001: per-user data was left behind"
        assert all(p.read_bytes() == b"Keep" for p in keep)
        try:
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Software\CastleTelemetryStudio\Setup"):
                raise AssertionError("001: stale Setup registration")
        except FileNotFoundError:
            pass

    installed()
    for path, header in captures.items():
        path.write_bytes(header)
    for path in keep:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(b"Keep")
    removed()
    assert all(p.read_bytes() == header for p, header in captures.items())
    installed()
    assert all(p.read_bytes() == header for p, header in captures.items())
    removed("/CTDeleteRecordings=1", f"/CTConfirmRecordingFolder={logs}")
    # The previous two command-line acknowledgements cannot take the place
    # of an interactive two-second hold.
    assert all(p.read_bytes() == header for p, header in captures.items())
    installed()
    assert all(p.read_bytes() == header for p, header in captures.items())
    original = next(iter(captures))
    original.write_bytes(captures[original])
    removed("/CTDeleteRecordings=1", f"/CTConfirmRecordingFolder={root}")
    assert original.read_bytes() == captures[original], "001: wrong confirmation path"
    installed()
    # Replace a parent with a junction after setup. Even an exact textual
    # confirmation cannot authorise following it to delete another directory.
    moved = root / "Original logs"
    logs.rename(moved)
    subprocess.run(["cmd.exe", "/d", "/c", "mklink", "/J", logs, moved], check=True)
    removed("/CTDeleteRecordings=1", f"/CTConfirmRecordingFolder={logs}")
    assert (moved / original.name).read_bytes() == captures[original]
    print("001: retained, reinstalled, rejected legacy switches, mismatched and redirected paths")

    # The cc-plugins loader is shared even if no other plugin is currently installed.
    for case in ("installed", "shared", "pre-existing"):
        clean = root / case
        clean.mkdir()
        (clean / "castle.exe").write_bytes(b"Game")
        loader = clean / "dinput8.dll"
        if case == "pre-existing":
            shutil.copyfile(payload / "cc-plugins/dinput8.dll", loader)
        subprocess.run([exe, *quiet, "/LANG=enGB", f"/DIR={app}", f"/CTGame={clean}",
                        f"/CTRecordings={clean / 'telemetry-logs'}"], check=True, timeout=600)
        assert sha256(loader) == LOADER_SHA256
        assert not loader_marker()
        if case == "shared":
            (clean / "plugins/cc-ping.dll").write_bytes(b"Keep")
            (clean / "ping.json").write_bytes(b"{}")
        subprocess.run([app / "unins000.exe", *quiet], check=True, timeout=300)
        # Inno's detached worker can still be finishing usPostUninstall.
        until = time.monotonic() + 20
        while time.monotonic() < until and app.exists():
            time.sleep(.2)
        assert not app.exists()
        assert sha256(loader) == LOADER_SHA256
        assert (clean / "plugins").exists() == (case == "shared")
        if case == "shared":
            assert (clean / "plugins/cc-ping.dll").read_bytes() == b"Keep"
            assert (clean / "ping.json").read_bytes() == b"{}"
    print("Verified uninstall keeps dinput8.dll with empty plugins, a ping plugin or a pre-existing loader")


def loader_marker():
    import winreg
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Software\CastleTelemetryStudio\Setup") as key:
        try:
            return winreg.QueryValueEx(key, "OwnedLoader")[0]
        except FileNotFoundError:
            return None


def check_default_rename(previous, current, root):
    """Exercise migration only on a disposable Windows runner with a tiny payload."""
    import time
    if os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted" or os.name != "nt":
        raise RuntimeError("Use a disposable GitHub-hosted Windows runner")
    local = Path(os.environ["LOCALAPPDATA"])
    old = local / "Programs/Castle Telemetry Studio"
    new = local / "Programs/Castle-Telemetry-Studio"
    quiet = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/LANG=enGB"]
    diagnostics = root / "diagnostics"
    diagnostics.mkdir(parents=True)

    def run(exe, *args):
        subprocess.run([exe, *quiet, *args], check=True, timeout=240)

    def close_studio(app, phase):
        log = diagnostics / f"studio-{phase}-move.log"
        env = {**os.environ, "CT_APP": str(app / "castle-telemetry-studio.exe"), "CT_TRACE": str(log)}
        print(f"Patched Studio {phase} move, log {log}", flush=True)
        subprocess.run(["pwsh", "-NoProfile", "-Command", """
            $ErrorActionPreference = 'Stop'
            function Write-StudioCheck([string] $message) {
              Add-Content -LiteralPath $env:CT_TRACE -Value $message -Encoding utf8
              Write-Host $message
            }
            try {
              Write-StudioCheck "Starting $env:CT_APP"
              $p = Start-Process -FilePath $env:CT_APP -ArgumentList '--direct3d','--no-reopen' -PassThru
              Write-StudioCheck "Waiting for the main window of PID $($p.Id)"
              for ($i=0; $i -lt 90 -and !$p.HasExited -and $p.MainWindowHandle -eq [IntPtr]::Zero; $i++) {
                Start-Sleep -Milliseconds 500
                $p.Refresh()
              }
              if ($p.HasExited) {
                throw "Studio exited before the main window was ready (exit code $($p.ExitCode))"
              }
              Write-StudioCheck "Main window handle after polling: $($p.MainWindowHandle)"
              Start-Sleep -Seconds 3
              $p.Refresh()
              if ($p.HasExited) {
                throw "Studio exited before the close request (exit code $($p.ExitCode))"
              }
              if ($p.MainWindowHandle -eq [IntPtr]::Zero) {
                throw 'Studio has no main window to close after waiting for startup'
              }
              Write-StudioCheck "Requesting close of window $($p.MainWindowHandle)"
              if (!$p.CloseMainWindow()) {
                if ($p.HasExited) {
                  throw "Studio exited during the close request (exit code $($p.ExitCode))"
                }
                throw 'Studio rejected the close request'
              }
              Write-StudioCheck 'Studio accepted the close request'
              if (!$p.WaitForExit(30000)) {
                throw 'Studio did not exit within 30 seconds of the close request'
              }
              Write-StudioCheck "Studio exit code $($p.ExitCode)"
              if ($p.ExitCode -ne 0) {
                throw "Studio exited with code $($p.ExitCode) after the close request"
              }
            } catch {
              Write-StudioCheck $_.Exception.Message
              throw
            }
        """], check=True, env=env, timeout=100)

    for case in ("blocked", "same-name", "default", "fresh", "patched"):
        assert not old.exists() and not new.exists()
        parent = root / case
        parent.mkdir(parents=True)
        app = parent / old.name if case == "same-name" else old
        if case == "fresh":
            app = new
        run(current if case == "fresh" else previous, "/TASKS=startmenu,associations",
            f"/CTRecordings={parent / 'logs'}", *([f"/DIR={app}"] if case == "same-name" else []))
        assert (app / "castle-telemetry-studio.exe").is_file()
        (app / "resource_packs/user.cctpack").write_bytes(b"Custom pack")
        if case == "blocked":
            new.mkdir()
            (new / "note").write_bytes(b"Occupied")
        if case == "patched":
            # The old installer and already-patched executable exercise the
            # same handoff as a real release, without downloading more packs.
            close_studio(app, "before")
            until = time.monotonic() + 60
            while time.monotonic() < until:
                if (new / "unins000.exe").is_file() and not old.exists():
                    receipt = json.loads((local / "CastleTelemetryStudio/installation.json").read_bytes())
                    if Path(receipt["studio"]) == new:
                        break
                time.sleep(.5)
            assert not old.exists() and (new / "unins000.exe").is_file()
            app = new
            time.sleep(3)
            # The helper runs outside Studio and can retire on the next normal exit.
            cache = local / "CastleTelemetrySetup"
            assert any(cache.glob("move-default-*.exe"))
            close_studio(app, "after")
            assert not cache.exists()
            # Tiny CI stand-in is deliberately outside the official pack list.
            (app / "resource_packs/test.cctpack").unlink()
        else:
            run(current)
        if case == "default":
            assert not old.exists()
            app = new
        if case == "blocked":
            assert (new / "note").read_bytes() == b"Occupied" and len(list(new.iterdir())) == 1
            (new / "note").unlink()
            new.rmdir()
        if case == "same-name":
            assert not new.exists()
        receipt = json.loads((local / "CastleTelemetryStudio/installation.json").read_bytes())
        assert Path(receipt["studio"]) == app and Path(receipt["packs"]) == app / "resource_packs"
        assert (app / "resource_packs/user.cctpack").read_bytes() == b"Custom pack"
        (app / "resource_packs/user.cctpack").unlink()
        uninstaller = app / "unins000.exe"
        log = diagnostics / f"uninstall-{case}.log"
        print(f"Uninstall {case} using {uninstaller}, log {log}", flush=True)
        result = subprocess.run([uninstaller, *quiet, f"/LOG={log}"], timeout=240)
        print(f"Uninstall {case} exit code {result.returncode}, log {log}", flush=True)
        result.check_returncode()
        until = time.monotonic() + 25
        while app.exists() and time.monotonic() < until:
            time.sleep(.25)
        assert not (app / "castle-telemetry-studio.exe").exists() and not uninstaller.exists()
        for folder in (app / "resource_packs", app):
            if folder.exists():
                folder.rmdir()
        print("Verified default Studio directory:", case, flush=True)


def check_legacy_loader(previous, current, root):
    """Run the previous Inno removal code against a patched Studio on a disposable runner."""
    import time
    if os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted" or os.name != "nt":
        raise RuntimeError("Use a disposable GitHub-hosted Windows runner")
    quiet = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]
    for case in ("restart", "uninstall-first", "setup-upgrade"):
        game = root / case / "Game"
        game.mkdir(parents=True)
        (game / "castle.exe").write_bytes(b"Mock game")
        loader = game / "dinput8.dll"
        app = root / case / "Studio"
        studio = app / "castle-telemetry-studio.exe"
        remove = [app / "unins000.exe", *quiet]
        args = [*quiet, "/LANG=enGB", f"/DIR={app}", f"/CTGame={game}",
                f"/CTRecordings={game / 'telemetry-logs'}"]
        subprocess.run([previous, *args], check=True, timeout=300)
        assert sha256(loader) == LOADER_SHA256 and Path(loader_marker()).samefile(loader)
        if case == "setup-upgrade":
            subprocess.run([current, *args, "/CTRepair"], check=True, timeout=300)
        elif case == "restart":
            subprocess.run([studio, "--version"], check=True, timeout=30)
        else:
            # The old uninstaller has already cached the marker. It must stop
            # before removing a single component, then succeed on retry.
            subprocess.run(remove, timeout=300)
            assert studio.exists() and (game / "plugins/castle-telemetry.dll").exists()
        assert not loader_marker() and sha256(loader) == LOADER_SHA256
        subprocess.run(remove, check=True, timeout=300)
        until = time.monotonic() + 20
        while app.exists() and time.monotonic() < until:
            time.sleep(.2)
        assert not app.exists() and not (game / "plugins").exists()
        assert sha256(loader) == LOADER_SHA256
        print("Verified dinput8.dll after legacy uninstall:", case)


def build(version, assets, test=False):
    if (assets / SETUP).exists():
        raise FileExistsError(f"Remove the previous {SETUP} before building")
    # Use the same GitHub-hosted scratch drive as the development checks.
    # Windows TEMP can contain the runner account's 8.3 alias.
    scratch = os.environ.get("RUNNER_TEMP") if test else None
    with tempfile.TemporaryDirectory(dir=scratch) as temp:
        work = Path(temp)
        payload = work / "payload"
        stage(version, assets, payload)
        stage_icon(version, payload)
        language_file(payload)
        history = None
        if test and (source := os.environ.get("CT_RELEASE_HISTORY")):
            pages = json.loads(Path(source).read_text(encoding="utf-8-sig"))
            history = [release for page in pages for release in page]
        previous_plugins(version, payload / "legacy-plugins.txt", history)
        out = work / "out"
        out.mkdir()
        subprocess.run([
            compiler(), f"/DAppVersion={version}", f"/DPayloadDir={payload}",
            f"/O{out}", f"/F{Path(SETUP).stem}", str(ROOT / "installer/setup.iss"),
        ], check=True)
        exe = out / SETUP
        if set(out.iterdir()) != {exe} or not exe.is_file() or not 0 < exe.stat().st_size < 2**31:
            raise ValueError("Expected one self-contained installer smaller than 2 GiB")
        with exe.open("rb") as stream:
            if stream.read(2) != b"MZ":
                raise ValueError("Expected a Windows setup executable")
        if test:
            smoke_test(version, exe, payload, verify_choices=True)
        shutil.move(exe, assets / SETUP)
    digest = f"{sha256(assets / SETUP)}  {SETUP}\n"
    (assets / "SETUP_SHA256").write_text(digest, encoding="ascii", newline="\n")
    print(digest, end="")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("version")
    parser.add_argument("assets", type=Path)
    parser.add_argument("--smoke-test", action="store_true",
                        help="Install, repair and uninstall on a disposable GitHub-hosted Windows runner")
    args = parser.parse_args()
    build(args.version, args.assets.resolve(), args.smoke_test)

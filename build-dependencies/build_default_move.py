"""Temporary Windows maintenance package for clients that still patch the old default in place."""
import json
from pathlib import Path
import re
import subprocess
import tempfile
import tomllib
import build_installer as setup

root = setup.ROOT
version = tomllib.loads((root / "castle-telemetry-studio/Cargo.toml").read_text())["package"]["version"]
with tempfile.TemporaryDirectory() as folder:
    payload = Path(folder)
    setup.language_file(payload)
    # A patch updates the existing files. Record their new exact names for
    # removal without copying packs or claiming any user-created files.
    packs = json.loads((root / "build-dependencies/packs.json").read_text())
    lines = []
    for name in packs:
        if not re.fullmatch(r"castle-[A-Za-z0-9_.-]+\.cctpack", name):
            raise ValueError(name)
        lines.append('Type: files; Name: "{app}\\resource_packs\\' + name + '"; Check: MovedDefaultPacks')
    (payload / "moved-packs.isi").write_text("\n".join(lines) + "\n", encoding="ascii")
    subprocess.run([setup.compiler(), "/DMoveOnly", f"/DAppVersion={version}", f"/DPayloadDir={payload}",
                    f"/O{root}", "/Fmove-default", root / "installer/setup.iss"], check=True)

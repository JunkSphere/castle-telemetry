"""Make seven synthetic fixtures locally, without a game or captured session.

Run with Python 3.11+, a C++17 compiler, and the path to a built Studio CLI.
This script does not read a game directory or use the network.
"""
import argparse
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
STUDIO = ROOT / "castle-telemetry-studio"
TOOLS = STUDIO / "tools"
EXAMPLES = STUDIO / "examples"


def run(*args):
    subprocess.run(args, cwd=ROOT, check=True)


def generate(cli, cxx, dest):
    import sys
    dest.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=dest) as temp:
        work = Path(temp)
        for name, script in (
            ("actors", "make_actor_demo.py"),
            ("attributes", None),
            ("camera-demo", "make_demo.py"),
            ("effects", "make_effects_demo.py"),
            ("projectiles", "make_projectile_demo.py"),
            ("slot-demo", "make_slot_demo.py"),
        ):
            raw = work / (name + ".jsonl")
            if script:
                run(sys.executable, TOOLS / script, raw)
            else:
                # This test's fake VM writes five ticks to the given path.
                exe = work / ("fixture.exe" if os.name == "nt" else "fixture")
                source = ROOT / "castle-telemetry/tests/attributes_test.cpp"
                if Path(cxx).stem.lower() in ("cl", "clang-cl"):
                    run(cxx, "/std:c++17", "/EHsc", "/Fe:" + str(exe),
                        "/Fo:" + str(work / "fixture.obj"), source)
                else:
                    run(cxx, "-std=c++17", source, "-o", exe)
                run(exe, raw)
            target = work / ("synthetic-" + name + ".cctlog")
            if name == "slot-demo":
                target = work / "plain-slot.log"
            run(cli, "convert", raw, "-o", target)
            if name in ("slot-demo", "camera-demo"):
                label = "slot-demo" if name == "slot-demo" else "scene-art-demo"
                run(cli, "bundle", target, "--manifest", EXAMPLES / "art/manifest.json",
                    "-o", work / ("synthetic-" + label + ".cctlog"))
        files = sorted(work.glob("synthetic-*.cctlog"))
        if len(files) != 7:
            raise RuntimeError("Expected seven local examples")
        for path in files:
            target = dest / path.name
            if target.exists() and target.read_bytes() != path.read_bytes():
                raise FileExistsError(f"Move the existing file before regenerating {target}")
        for path in files:
            if not (dest / path.name).exists():
                path.rename(dest / path.name)
        print(f"Verified {len(files)} synthetic examples in {dest}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("studio", type=Path)
    parser.add_argument("--cxx", default=os.environ.get("CXX", "c++"))
    parser.add_argument("--out", type=Path, default=EXAMPLES)
    args = parser.parse_args()
    generate(args.studio.resolve(strict=True), args.cxx, args.out.resolve())

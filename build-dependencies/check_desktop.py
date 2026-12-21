"""Smoke-test an unpacked Studio desktop binary with synthetic-scene-art-demo.cctlog."""
import argparse
import csv
import json
from pathlib import Path
import subprocess
import tempfile
import tomllib


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def check(binary, source, work):
    def run(*args, reject=False):
        result = subprocess.run([binary, *args], cwd=work, capture_output=True, timeout=120)
        if result.returncode != (1 if reject else 0):
            raise RuntimeError(f"{args} returned {result.returncode}: {result.stderr.decode(errors='replace')}")
        return result.stderr if reject else result.stdout

    def extract(path, folder):
        run("extract", path, "-o", folder)
        return {p.name: p.read_bytes() for p in folder.iterdir()}

    def demo(path, name, reduced):
        out = work / f"{name}.cctdemo"
        run("save-demo", path, "-o", out, *(["--compact-timing"] if reduced else []))
        data = extract(out, work / name)
        rows = [json.loads(line) for line in data["session.jsonl"].splitlines()]
        tags = rows[0]["demo_conversion"].get("event_timing_omitted", [])
        require(("camera_state" in tags and "player_name" in tags) if reduced else not tags,
                f"{name}: wrong timing disclosure")
        return out, rows

    def audit(path, name):
        # A single reader must seek backwards across the scene boundary and revisit both scenes.
        ticks = [1, 149, 150, 300, 150, 1]
        folder = work / f"audit-{name}"
        run("audit-render", path, "-o", folder, "--jobs", "1", "--context", "1",
            "--ticks", ",".join(map(str, ticks)))
        with (folder / "ticks-000.tsv").open(encoding="utf-8", newline="") as stream:
            rows = list(csv.DictReader(stream, delimiter="\t"))
        require([int(r["tick"]) for r in rows] == ticks and rows[1]["scene"] != rows[2]["scene"]
                and rows[0] == rows[-1] and rows[2] == rows[-2]
                and all(int(r["actors"]) > 0 for r in rows), f"{name}: inconsistent render audit")
        return rows

    version = run("--version").decode().strip()
    manifest = Path(__file__).resolve().parents[1] / "castle-telemetry-studio/Cargo.toml"
    expected = tomllib.loads(manifest.read_text(encoding="utf-8"))["package"]["version"]
    require(version.endswith(" " + expected), f"Expected Studio {expected}, got {version!r}")
    original = source.read_bytes()
    summary = json.loads(run("inspect", source))
    require(summary["recording"]["kind"] == "log" and summary["capture_stopped"]
            and summary["ticks"] == 300 and summary["embedded_art"]["images"] > 0,
            "Expected the complete synthetic scene and artwork Log")
    streams = extract(source, work / "original")
    require(streams.get("session.assets"), "Missing embedded artwork")
    compressed = work / "compressed.cctlog"
    run("compress", source, "-o", compressed)
    require(extract(compressed, work / "compressed") == streams, "Lossless stream mismatch")
    require(json.loads(run("inspect", compressed)) == summary, "Compressed Log summary changed")
    reference = audit(source, "original")
    require(audit(compressed, "compressed") == reference, "Compressed Log render audit changed")

    # Each camera row is the first clock in its tick, so even Reduced Demo must keep it.
    def clocks(rows):
        return [(r["context"], r["tick"], r["event"], r["qpc"]) for r in rows if "tick" in r]

    timeline = clocks(map(json.loads, streams["session.jsonl"].splitlines()))
    for name, reduced in (("full", False), ("reduced", True)):
        out, rows = demo(source, name, reduced)
        info = json.loads(run("inspect", out))
        require(info["recording"]["kind"] == "demo" and info["capture_stopped"]
                and info["ticks"] == summary["ticks"] and info["qpc_frequency"] == summary["qpc_frequency"]
                and info["embedded_art"] == summary["embedded_art"], f"{name}: invalid Demo summary")
        require(clocks(rows) == timeline, f"{name}: timeline or fallback clocks changed")
        require(audit(out, name) == reference, f"{name}: render audit changed")

    # Exercise an eligible, non-anchor event separately without modifying the bundled sample.
    raw = work / "clock.jsonl"
    probe = work / "clock.cctlog"
    events = [{"event": "session", "schema": 1, "qpc_frequency": 1000},
              {"event": "tick_begin", "context": 1, "tick": 1, "qpc": 10},
              {"event": "player_name", "context": 1, "tick": 1, "qpc": 11, "uid": 1, "name": "A"},
              {"event": "tick_end", "context": 1, "tick": 1, "qpc": 13},
              {"event": "stopped"}]
    raw.write_text("".join(json.dumps(row) + "\n" for row in events), encoding="utf-8")
    run("convert", raw, "-o", probe)
    _, full = demo(probe, "clock-full", False)
    _, reduced = demo(probe, "clock-reduced", True)
    require(full[1:] == events[1:], "Full Demo changed the timing probe")
    del events[2]["qpc"]
    require(reduced[1:] == events[1:], "Reduced Demo should omit only the player name timestamp")

    parts = work / "parts"
    limit = 128 + (len(original) + 2) // 3
    run("split", source, "-o", parts, "--limit", str(limit))
    pieces = sorted(parts.glob("*.cctpart"))
    require(len(pieces) == 3 and all(128 < p.stat().st_size <= limit for p in pieces),
            "Unexpected split sizes including headers")
    joined = work / "joined.cctlog"
    run("join", pieces[-1], "-o", joined)
    require(joined.read_bytes() == original, "Rejoined bytes changed")
    damaged = bytearray(pieces[1].read_bytes())
    damaged[-1] ^= 1
    pieces[1].write_bytes(damaged)
    output = work / "corrupt.cctlog"
    error = run("join", pieces[0], "-o", output, reject=True)
    require(b"Corrupt split payload" in error and not output.exists(), "Corrupt part was not rejected cleanly")
    require(source.read_bytes() == original, "Bundled example changed")
    print(f"{version} passed lossless, Demo timing, render seek, split, join and corruption checks")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("example", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="studio desktop ") as temp:
        check(args.binary.resolve(strict=True), args.example.resolve(strict=True), Path(temp))

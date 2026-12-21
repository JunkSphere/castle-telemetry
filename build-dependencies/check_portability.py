"""Exchange synthetic recordings across OSes. Run write once per host and read each corpus."""

import argparse
import json
from pathlib import Path
import struct
import subprocess
import tempfile


ART = Path(__file__).resolve().parents[1] / "castle-telemetry-studio/examples/art"
FREQUENCY = 10_000_000
TICKS = 128
PID = 7
# Seed and first two native draw values from Studio's tests/formats.rs.
DRAWS = (3510405877, 4290933890)


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def clock(tick):
    return 9_870_000_000_000 + tick * 333_333


def gameplay():
    yield dict(event="session", schema=1, qpc_frequency=FREQUENCY, pid=PID,
               rng_enabled=True, rng_format="CCTRNG01", rng_stream=2, intra_tick=True,
               properties=["x", "health"])
    seq = 0
    for tick in range(1, TICKS + 1):
        start = clock(tick)

        def row(event, offset, **fields):
            nonlocal seq
            seq += 1
            return dict(event=event, seq=seq, qpc=start + offset, context=1, thread=42,
                        tick=tick, **fields)

        yield row("tick_begin", 0)
        yield row("player_name", 7, uid=1, name="Test – 雪")
        # Two ordered writes to the same property, with distinct subtick clocks.
        x = tick * 2
        changes = [[i, start + i * 11, 1, "x", [4, x + i - 3], [4, x + i - 2]] for i in (1, 2)]
        yield row("attribute_writes", 22, changes=changes)
        yield row("entity", 27, uid=1, role="player", slot=1, flags=1,
                  properties={"x": dict(status="ok", type=4, value=x)})
        yield row("tick_end", 33, scene="SYNTHETIC-CAMERA-DEMO", flags=0, writes=2)
    yield dict(event="stopped", stop_reason="normal_process_exit", qpc=clock(TICKS + 1))


def rng_stream():
    data = bytearray(struct.pack("<8sIIQI36x", b"CCTRNG01", 1, 128, FREQUENCY, PID))

    def record(kind, tick, offset, *words):
        seq = (len(data) - 64) // 128 + 1
        scoped = int(tick != 0)
        data.extend(struct.pack("<4Q24I", seq, clock(tick) + offset, tick, 0, kind, scoped,
                                scoped, 42, *words, *([0] * (20 - len(words)))))

    index = 624
    record(4, 0, 0, 4357, 0, index)
    for tick in range(1, TICKS + 1):
        record(6, tick, 0, index)
        if tick <= len(DRAWS):
            record(3, tick, 17, DRAWS[tick - 1], index, tick, 0, 0, 0, 0, 0, tick)
            index = tick
        record(7, tick, 33, index)
    record(8, 0, clock(TICKS + 1) - clock(0), len(DRAWS), 0, 0, 0, 1)
    return bytes(data)


def source_streams():
    # Byte writes deliberately avoid host-dependent line endings or code pages.
    rows = (json.dumps(r, ensure_ascii=False, separators=(",", ":")) + "\n" for r in gameplay())
    return {"session.jsonl": "".join(rows).encode("utf-8"), "session.rng": rng_stream()}


def split_limit(path):
    return 128 + (path.stat().st_size + 2) // 3


def write(run, folder, scratch):
    folder.mkdir(parents=True)
    for name, data in source_streams().items():
        (scratch / name).write_bytes(data)
    plain = folder / "plain.cctlog"
    bundled = folder / "bundled.cctlog"
    maximum = folder / "maximum.cctlog"
    run("convert", scratch / "session.jsonl", "--rng", scratch / "session.rng", "-o", plain)
    run("bundle", plain, "--manifest", ART / "manifest.json", "-o", bundled)
    run("compress", bundled, "-o", folder / "compressed.cctlog")
    run("compress", bundled, "--max-compression", "-o", maximum)
    run("save-demo", maximum, "-o", folder / "full.cctdemo")
    run("save-demo", maximum, "--compact-timing", "-o", folder / "reduced.cctdemo")
    run("split", maximum, "--limit", str(split_limit(maximum)), "-o", folder / "parts")


def check_demo(data, reduced):
    header, *events = map(json.loads, data.splitlines())
    omitted = header["demo_conversion"].get("event_timing_omitted", [])
    require(not header["rng_enabled"] and not header["intra_tick"]
            and ("player_name" in omitted) == reduced, "Wrong Demo disclosure")
    source = gameplay()
    next(source)  # The independent projection below handles all non-header rows.
    expected = (r for r in source if r["event"] != "attribute_writes")
    for n, (actual, row) in enumerate(zip(events, expected, strict=True), 1):
        if "seq" in row:
            row["seq"] = n
        row.pop("writes", None)
        if reduced and row["event"] == "player_name":
            del row["qpc"]
        require(actual == row, f"Unexpected Demo row {n} (reduced={reduced}): {actual}")


def read(run, folder, scratch):
    def extract(path, kind="log"):
        info = json.loads(run("inspect", path))
        require(info["recording"]["kind"] == kind and info["ticks"] == TICKS
                and info["preferred_context"] == 1 and info["qpc_frequency"] == FREQUENCY
                and info["capture_stopped"] and info["normal_close"], f"Invalid timeline in {path}")
        if kind == "log":
            require(info["rng_clean"] and info["rng_coherence"]["status"] == "Coherent"
                    and info["verified_rng_draws"] == len(DRAWS)
                    and info["verified_rng_tick_indices"] == 2 * TICKS, f"RNG mismatch in {path}")
        target = scratch / path.name
        run("extract", path, "-o", target)
        return {p.name: p.read_bytes() for p in target.iterdir()}

    expected = source_streams()
    require(extract(folder / "plain.cctlog") == expected, "Changed raw gameplay or RNG")
    bundled = extract(folder / "bundled.cctlog")
    art = bundled["session.assets"]
    for png in ART.glob("*.png"):
        require(png.read_bytes() in art, f"Missing embedded artwork: {png.name}")
    expected["session.assets"] = art
    require(bundled == expected, "Bundling changed source streams")
    for name in ("compressed.cctlog", "maximum.cctlog"):
        require(extract(folder / name) == expected, f"Stream mismatch in {name}")
    for mode in ("full", "reduced"):
        streams = extract(folder / f"{mode}.cctdemo", "demo")
        check_demo(streams.pop("session.jsonl"), mode == "reduced")
        require(streams == {"session.assets": art}, f"{mode} Demo artwork or RNG mismatch")

    maximum = folder / "maximum.cctlog"
    parts = sorted((folder / "parts").glob("*.cctpart"))
    require(len(parts) == 3 and all(128 < p.stat().st_size <= split_limit(maximum) for p in parts),
            "Unexpected part sizes or count")
    require(extract(parts[1]) == expected, "Opening the middle part changed source streams")
    joined = scratch / "joined.cctlog"
    run("join", parts[-1], "-o", joined)
    require(joined.read_bytes() == maximum.read_bytes(), "Reassembled file differs")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("operation", choices=["write", "read"])
    parser.add_argument("studio", type=Path)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    binary = args.studio.resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="Studio portability ") as temp:
        def run(*cmd):
            result = subprocess.run([binary, *cmd], cwd=temp, capture_output=True,
                                    stdin=subprocess.DEVNULL, timeout=180)
            if result.returncode:
                raise RuntimeError(f"{cmd} failed: {result.stderr.decode(errors='replace')}")
            return result.stdout

        action = write if args.operation == "write" else read
        action(run, args.directory.resolve(), Path(temp))
        print(f"Studio portability {args.operation} passed for {args.directory.name}")

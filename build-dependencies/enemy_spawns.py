"""List observed enemy returns and first sightings in a local recording.

Python 3.10+, python -m pip install zstandard
python build-dependencies/enemy_spawns.py recording.cctlog s2_level9
python build-dependencies/enemy_spawns.py recording.cctlog s2_level9 --context 10 --visit 37
python build-dependencies/enemy_spawns.py --self-test

Visit numbers count all scenes within that context, as in Studio. A return
records the order in which calls finished. It does not prove when an enemy
became visible. A first sighting alone gives no spawn order. The input is
read only. No recordings are uploaded or created.
"""
import argparse
from dataclasses import dataclass, field
import json
from pathlib import Path

from measure_intra_tick import frames, LIMIT

RETURNS = ("f_NewEnemy_return", "f_InsertEnemy_return")


def records(chunks):
    carry = b""
    for stream, data, _ in chunks:
        if stream != 1:
            continue
        lines = (carry + data).split(b"\n")
        carry = lines.pop()
        if len(carry) > 2 * LIMIT:
            raise ValueError("Unexpectedly long gameplay record.")
        for line in lines:
            row = json.loads(line)
            if not isinstance(row, dict):
                raise ValueError("Invalid gameplay record.")
            if row.get("event") == "session" and row.get("schema") != 1:
                raise ValueError("Unsupported gameplay schema.")
            yield row
    if carry:
        raise ValueError("Incomplete final gameplay record.")


def number(value):
    return value if type(value) is int and value >= 0 else None


@dataclass
class Visit:
    context: int
    visit: int
    start: int
    end: int
    returns: dict = field(default_factory=dict)
    samples: dict = field(default_factory=dict)
    missing: int = 0

    def observe(self, tick, rows):
        self.end = tick
        # UIDs identify lives. Slots can be reused. Keep an unsequenced return
        # unranked, even if its entity appears early in the snapshot.
        for seq, uid, source, role, slot in sorted(rows, key=lambda r: (r[0] is None, r[0])):
            if not uid:
                self.missing += 1
            elif source:
                self.returns.setdefault(uid, (tick, seq, source))
            else:
                self.samples.setdefault(uid, (tick, role, slot))

    def lines(self):
        yield f"Context {self.context}  visit {self.visit}  ticks {self.start}-{self.end}"
        yield "Recorded returns by tick and sequence (unknown sequence = unranked)"
        yield "Tick\tSeq\tUID\tRole\tSlot\tFirst sample\tSource"
        for uid, (tick, seq, source) in self.returns.items():
            seen, role, slot = self.samples.get(uid, ("?", "?", "?"))
            order = seq if seq is not None else "?"
            yield f"{tick}\t{order}\t{uid}\t{role}\t{slot}\t{seen}\t{source}"
        yield "First seen only (no recorded return in this visit, spawn order unknown)"
        yield "Tick\tUID\tRole\tSlot"
        for uid, (tick, role, slot) in self.samples.items():
            if uid not in self.returns and role in ("enemy", "boss"):
                yield f"{tick}\t{uid}\t{role}\t{slot}"
        if self.missing:
            yield f"Skipped {self.missing} observations without a usable UID."


def find_visits(rows, level, context=None, visit=None):
    # Keep only one tick of compact observations per active context. tick_end
    # gives that tick's scene, even when identities were emitted before it.
    pending, previous, results = {}, {}, []

    def finish(ctx):
        tick, scene, samples = pending[ctx]
        last, index, current = previous.get(ctx, (None, 0, None))
        if last != scene:
            index += 1
            current = None
            if scene[0] == level and visit in (None, index):
                current = Visit(ctx, index, tick, tick)
                results.append(current)
            previous[ctx] = (scene, index, current)
        if current is not None:
            current.observe(tick, samples)

    for row in rows:
        ctx, tick = number(row.get("context")), number(row.get("tick"))
        if ctx is None or tick is None or context not in (None, ctx):
            continue
        if ctx in pending and pending[ctx][0] != tick:
            if pending[ctx][0] > tick:
                raise ValueError("Ticks are out of order within a recording context.")
            finish(ctx)
            del pending[ctx]
        if ctx not in pending:
            pending[ctx] = [tick, ("", 0), []]
        kind, slot = row.get("event"), number(row.get("slot"))
        seq, uid = number(row.get("seq")), number(row.get("uid"))
        if kind == "tick_end":
            pending[ctx][1] = (row.get("scene") or "", number(row.get("scene_id")) or 0)
        elif kind == "identity" and row.get("source") in RETURNS:
            pending[ctx][2].append((seq, uid, row["source"], None, None))
        elif kind == "entity" and row.get("role") in ("enemy", "boss", "player", "ally"):
            props = row.get("properties")
            active = props.get("active") if isinstance(props, dict) else None
            if isinstance(active, dict):
                active = active.get("value")
            if active != 0:
                pending[ctx][2].append((seq, uid, None, row["role"], slot if slot is not None else "?"))
    for ctx in pending:
        finish(ctx)
    return sorted(results, key=lambda v: (v.context, v.visit))


def self_test(codec):
    from io import BytesIO
    import struct
    import zlib
    from measure_intra_tick import FRAME, line

    def sample(kind, uid=0, tick=1, ctx=10, **fields):
        return line(event=kind, context=ctx, tick=tick, uid=uid, **fields)

    raw = b"".join([
        line(event="session", schema=1),
        sample("identity", 7, seq=22, source=RETURNS[1]),
        sample("identity", 8, seq=21, source=RETURNS[0]),
        sample("entity", 7, ctx=11, role="enemy", slot=9),
        sample("tick_end", ctx=11, scene="level1", scene_id=8),
        sample("identity", 9, seq=20, source="other"),
        sample("entity", 9, role="enemy", slot=1),
        sample("entity", 10, role="enemy", slot=3, properties={"active": {"value": False}}),
        sample("entity", 11, role="player", slot=1),
        sample("tick_end", scene="level1", scene_id=8),
        sample("entity", 7, tick=2, role="enemy", slot=2),
        sample("identity", 7, tick=2, seq=30, source=RETURNS[0]),
        sample("tick_end", tick=2, scene="level1", scene_id=8),
        sample("entity", 7, tick=3, role="enemy", slot=0),
        sample("tick_end", tick=3, scene="level1", scene_id=9),
    ])
    for version in (1, 2):
        body = bytearray(struct.pack("<8sII", f"CCTLOG0{version}".encode(), version, 16))
        for seq, (stream, block) in enumerate([(1, raw[:95]), (version+1, b"other"), (1, raw[95:])], 1):
            body.extend(FRAME.pack(stream, 0, len(block), len(block), seq, zlib.crc32(block), 0) + block)
        body.extend(FRAME.pack(0, 0, 0, 0, 4, 0, 0))
        rows = list(records(frames(BytesIO(body), codec)))
        a, b, c = find_visits(rows, "level1")
        assert list(a.returns) == [8, 7] and a.samples[7] == (2, "enemy", 2)
        assert a.end == 2 and 10 not in a.samples and "1\t9\tenemy\t1" in list(a.lines())
        assert "1\t11\tplayer\t1" not in list(a.lines()) and 8 not in a.samples
        assert not b.returns and b.samples[7] == (3, "enemy", 0)
        assert not c.returns and c.samples[7] == (1, "enemy", 9)
        assert find_visits(rows, "level1", 10, 2) == [b]
    print("Passed both recording formats, return order, UID joins, contexts and repeat visits.")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("recording", type=Path, nargs="?")
    parser.add_argument("level", nargs="?", help="Exact scene name, e.g. s2_level9")
    parser.add_argument("--context", type=int)
    parser.add_argument("--visit", type=int)
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    try:
        import zstandard as codec
    except ImportError:
        parser.error("Install zstandard with python -m pip install zstandard")
    if args.self_test:
        return self_test(codec)
    if not args.recording or not args.level:
        parser.error("Supply the recording file and the exact level name.")
    try:
        with args.recording.open("rb") as source:
            matches = find_visits(records(frames(source, codec)), args.level, args.context, args.visit)
    except OSError:
        parser.error("Cannot read this recording.")
    except (ValueError, RecursionError, codec.ZstdError):
        parser.error("Expected a complete CCTLOG01/02 recording with ordered gameplay ticks.")
    if not matches:
        parser.error("No matching scene visit. Check the level name, context and visit number.")
    for match in matches:
        print("\n".join(match.lines()), end="\n\n")


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Make synthetic slot handovers for Studio. Convert this JSONL and bundle examples/art/manifest.json."""
import argparse
import json
from pathlib import Path

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("output", type=Path)
args = parser.parse_args()


def properties(**values):
    return {key: {"status": "ok", "type": 16, "value": val} for key, val in values.items()}


with args.output.open("x", encoding="utf-8") as log:
    def emit(**fields):
        print(json.dumps(fields, separators=(",", ":")), file=log)

    emit(event="session", schema=1, build="SYNTHETIC-SLOT-DEMO", pid=0, qpc_frequency=30000)
    seq = 0
    for tick in range(1, 301):
        def record(kind, **fields):
            global seq
            seq += 1
            emit(event=kind, seq=seq, qpc=tick * 1000, tick=tick, context=1, thread=1, **fields)

        def actor(role, slot, uid, x, y, hp, maximum, **fields):
            record("entity", role=role, slot=slot, uid=uid,
                   properties=properties(x=x, y=y, health=hp, health_max=maximum, active=1, **fields))

        record("camera_state", frame_valid=True, source="SYNTHETIC",
               properties=properties(left=-424, right=424, top=-480, bottom=0))
        actor("player", 1, 1, -190, -180, 80, 100)
        actor("ally", 1, 3, -360, -315, 55, 70)
        actor("enemy", 2, 5, 630, -285, 50, 50, saved_counter=0)
        actor("enemy", 3, 6, 360, -125, 32.5, 80, saved_counter=4)
        if tick <= 90:
            actor("enemy", 1, 17, 175-tick, -175, 90-tick, 90, saved_counter=7)
        elif 100 <= tick <= 200:
            actor("enemy", 1, 40, 100+(tick-100)/2, -175, 125-(tick-100)*1.25, 125, saved_counter=7)
        elif tick > 200:
            actor("enemy", 1, 54, 180, -205, 250-(tick-201), 250, saved_counter=0)
        record("tick_end", flags=0, scene="SYNTHETIC-CAMERA-DEMO", scene_status="loaded",
               players=2, enemies=2 if 90 < tick < 100 else 3)
    emit(event="stopped", stop_reason="synthetic_fixture_end", qpc=301000)

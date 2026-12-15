"""Synthetic positions for the trail and explosion viewer test. No game assets."""
import json
import sys

def cell(v):
    return dict(status="ok", value=v)

with open(sys.argv[1], "x", encoding="utf-8") as out:
    def emit(kind, **kw):
        out.write(json.dumps(dict(event=kind, **kw), separators=(",", ":")) + "\n")

    emit("session", schema=1, build="SYNTHETIC-EFFECTS", pid=0, qpc_frequency=30000,
         rng_enabled=False, projectiles=True, boomerang_trails=True, explosions=True)
    seq = 0
    for t in range(1, 121):
        def event(kind, **kw):
            global seq
            seq += 1
            emit(kind, seq=seq, qpc=t*1000, context=1, thread=1, tick=t, **kw)

        def fx(uid, role, label, root, x, y, frame, total, **extra):
            flags = {"explosion": 2048, "boomerang_trail": 1024, "projectile": 32}[role]
            if label:
                extra["fx_label"] = label
            event("entity", uid=uid, slot=uid, role=role, flags=flags, frame=root, frames=227,
                  body_frame=frame, body_frames=total, x_scale=100, y_scale=100, facing="right",
                  properties=dict(x=cell(x), y=cell(y)), **extra)

        event("tick_begin", flags=1)
        event("camera_state", flags=0, frame_valid=True, properties={
            k: cell(v) for k, v in dict(left=-400, right=400, top=-200, bottom=200).items()})
        age = (t-1) % 60
        base = (t-1)//60*100
        if age < 50:
            fx(base+1, "projectile", None, 147, -340+age*14, -60, age%8+1, 9)
        for spawn in range(2, 50, 2):
            offset = age-spawn
            if 0 <= offset < 11:
                fx(base+spawn, "boomerang_trail", "boomerangtrail", 148, -340+(spawn-1)*14,
                   -60+(spawn%6)-3, offset+1, 16, inner_frame=(spawn-1)%8+1, inner_frames=9)
        if 14 <= age < 39:
            fx(base+70, "explosion", "playerbombexplode", 201, -125, 66, age-13, 26)
        if 28 <= age < 49:
            fx(base+71, "explosion", "explosion1", 128, 145, 82, age-27, 22)
        event("tick_end", scene="SYNTHETIC-EFFECTS", scene_id=1, flags=0)
    emit("stopped", seq=seq+1, stop_reason="normal_process_exit", process_exit_code=0)

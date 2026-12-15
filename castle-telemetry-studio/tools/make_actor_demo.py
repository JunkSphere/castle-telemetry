"""Local Studio visual regression data with invented inputs and positions."""
import json
import math
import sys

def cells(**values):
    return {k: dict(status="ok", value=v) for k, v in values.items()}

with open(sys.argv[1], "x", encoding="utf-8") as out:
    def emit(kind, **kw):
        out.write(json.dumps(dict(event=kind, **kw), separators=(",", ":")) + "\n")

    emit("session", schema=1, build="SYNTHETIC-ACTOR-TEST", pid=0,
         qpc_frequency=30000, rng_enabled=False, enemy_parts=True)
    # Only split level-embedded actors if every source byte matches this fixture.
    emit("art_source", seq=1, scene="level41",
         sha256="ad20c2faf3dc72494610c78cbe78cf7115ed90bd6b10ce88363b171db2160dcf")
    seq = 1
    for t in range(1, 121):
        cx, cy = (4096, -580) if t <= 60 else (46, -140)
        def event(kind, context=2, **kw):
            global seq
            seq += 1
            emit(kind, seq=seq, qpc=t*1000, context=context, thread=1, tick=t, **kw)

        def actor(uid, name, root, total, x, y, face, body=0, length=0,
                  props=None, role="enemy", **extra):
            if t in (1, 61):
                look = cells(instance_name=name)
                if role == "player":
                    look.update(cells(helmet=2, shield=2, emblem=2, weapon=3, beefy=False))
                event("appearance", uid=uid, slot=1 if role=="player" else uid,
                      properties=look)
            if body:
                extra.update(body_frame=body, body_frames=length)
            event("entity", uid=uid, slot=1 if role=="player" else uid, role=role,
                  flags=int(role=="player"), frame=root, frames=total,
                  x_scale=face*100, y_scale=100, facing="left" if face<0 else "right",
                  properties=cells(x=x+cx,y=y+cy,active=True,alive=True,health=100,health_max=100,
                                   **(props or {})), **extra)

        if t <= 5:
            event("tick_begin", context=1, flags=0)
        event("tick_begin", flags=1)
        event("camera_state", flags=0, frame_valid=True, properties=cells(
            left=cx-470, right=cx+470, top=cy-220, bottom=cy+220))
        if t == 1:
            event("input_mapping", uid=11, slot=1, properties=cells(left=1, right=2, jump=3))
        event("input_state", phase="begin", known_codes=[1,2,3], down_codes=[1,2])
        event("key_queries", returned_true=[2 if t%2 else 1], returned_false=[3])
        attrs = dict(count=1, changes=[])
        if t == 1:
            attrs.update(reset=True, names=[[1,"flag"]])
        if t in (1, 15, 31):
            attrs.update(changes=[[1,1,4,3 if t==15 else 1]])
        def player(root, body=0, total=0, **extra):
            actor(11,"p1",root,254,0,100,1,body,total,role="player",attrs=attrs,**extra)

        if t <= 60:
            if 31<=t<=47:
                player(120, t-30, 17)
            else:
                player(3, (t-1)%13+1, 13)
            x = round(30*math.sin(t*0.2),2)
            y = round(8*math.cos(t*0.2),2)
            actor(1,"e_scorp",2,8,-330+t,80,1,(t-1)%7+1,7)
            actor(2,"e_scorp",2,8,330-t,80,-1,(t-1)%7+1,7)
            actor(3,"ant1",11,23,-210,-50,1,3,9,props=dict(head_x=x,head_y=y))
            actor(4,"ant2",11,23,210,-50,-1,3,9,body_parts={
                "head2":[x,y-60,t%13+1,13],"body":[x/2,y/2-45,1,1],"head":[x,y-60,1,1]})
        else:
            step = min(30,t-60)
            measured = dict(prompt_frame=(t-90)%9+1,prompt_frames=9) if t>=105 else {}
            player(173, child_frame=step, child_frames=41, **measured)
            actor(5,"e_barboss",11,23,325,40,-1,(t-61)%36+1,36)
        event("tick_end", scene="level41" if t<=60 else "level7",
              scene_id=1 if t<=60 else 2, flags=0)
    emit("stopped", seq=seq+1, stop_reason="normal_process_exit", process_exit_code=0)

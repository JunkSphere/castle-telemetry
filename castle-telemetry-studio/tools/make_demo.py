#!/usr/bin/env python3
"""Create an explicitly synthetic camera/positions fixture for UI testing.
Run Studio's convert command on its JSONL output to create a .cctlog.
This does not contain captured gameplay, game art, or proof of camera correctness.
"""
import argparse,json,math
from pathlib import Path
p=argparse.ArgumentParser(description=__doc__);p.add_argument('output',type=Path);a=p.parse_args()
def value(v):return {'status':'ok','type':16,'value':v}
with a.output.open('x') as f:
 def emit(v):f.write(json.dumps(v,separators=(',',':'))+'\n')
 emit({'event':'session','schema':1,'build':'SYNTHETIC-DEMO-NOT-GAMEPLAY','pid':0,'qpc_frequency':30000,'rng_enabled':False,'properties':['x','y','health','health_max','active','body_y']})
 seq=0
 for tick in range(1,301):
  cx=tick*2;cy=-240
  def event(name,**fields):
   global seq
   seq+=1;emit(dict(event=name,seq=seq,qpc=tick*1000,context=1,tick=tick,thread=1,**fields))
  event('camera_state',flags=0,frame_valid=True,source='SYNTHETIC-FIXTURE',properties={k:value(v) for k,v in {'left':cx-424,'right':cx+424,'top':-480,'bottom':0,'camera_x':-cx,'camera_y':100,'scale':100,'scale_mod':1,'GAME_WIDTH':848,'GAME_HEIGHT':480,'rot':0}.items()})
  for uid,x,y in [(1,cx-150,-180),(2,cx+190+100*math.sin(tick/30),-180),(3,cx+650,-160)]:
   event('entity',flags=1 if uid==1 else 0,role='player' if uid==1 else 'ally' if uid==3 else 'enemy',slot=uid,uid=uid,properties={k:value(v) for k,v in {'x':x,'y':y,'health':80 if uid==1 else 60,'health_max':100,'active':1,'body_y':0}.items()})
  event('tick_end',flags=0,scene='SYNTHETIC-CAMERA-DEMO' if tick<150 else 'SYNTHETIC-SECOND-SCENE',scene_status='loaded',players=1,enemies=2)
 emit({'event':'stopped','stop_reason':'synthetic_fixture_end','qpc':301000})

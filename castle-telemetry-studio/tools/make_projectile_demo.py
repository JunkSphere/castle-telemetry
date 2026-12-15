"""Synthetic FX playback fixture, with no captured gameplay or game art.
Convert the JSONL using Studio, then optionally auto-art with matching vanilla data.
Root and body totals were read from the supplied vanilla FX movie.
"""
import json,sys
def cell(v): return dict(status='ok',value=v)
with open(sys.argv[1], 'x',encoding='utf-8') as f:
    def emit(name,**kw):
        f.write(json.dumps(dict(event=name,**kw),separators=(',',':'))+'\n')
    emit('session',schema=1,build='SYNTHETIC-PROJECTILE-DEMO',pid=0,qpc_frequency=30000,rng_enabled=False,projectiles=True)
    seq=0
    for t in range(1,121):
        def event(name,**kw):
            global seq
            seq+=1
            emit(name,seq=seq,context=1,qpc=1000*t,tick=t,thread=1,**kw)
        event('tick_begin',flags=1)
        event('camera_state',flags=0,frame_valid=True,properties={k:cell(v) for k,v in dict(left=-424,right=424,top=-480,bottom=0).items()})
        for i,(name,root,body,total,sign) in enumerate([
                ('arrow',45,1,15,1),('general_projectile',36,25,74,-1),
                ('troll_arrow',49,4,15,-1),('dagger',38,1+(t-1)%10,10,1)]):
            age=(t-1)%60
            if age>=56:continue
            props=dict(x=sign*(-330+12*age),y=-270+i*70,item_type=name,speed_x=12*sign,speed_y=-6+0.2*age if i==0 else 0)
            if i==1:props['projectile_type']=25
            event('entity',role='projectile',flags=32,uid=i+1+4*((t-1)//60),slot=i+1,frame=root,frames=227,
                  body_frame=body,body_frames=total,body_offset_x=0,body_offset_y=-40-(age*(56-age)*0.09 if i==0 else 0),
                  body_rotation=props['speed_y']*2,x_scale=100*sign,y_scale=100,facing='right' if sign>0 else 'left',
                  properties={k:cell(v) for k,v in props.items()})
        event('tick_end',flags=0,scene='SYNTHETIC-PROJECTILES',scene_status='loaded',players=0,enemies=0)
    emit('stopped',seq=seq+1,stop_reason='synthetic_fixture_end',qpc=121000)

#!/usr/bin/env python3
"""Streaming completeness and milestone checks; no anti-cheat judgments.
Usage: python validate_log.py telemetry.jsonl [--require-milestone]
Exit: 0 structurally usable; 1 structural failure; 2 milestone missing.
Warnings report capture incompleteness even when exit status is zero.
A pass does not establish that 30 Hz boundaries or entity lifetimes are correct.
"""
import argparse, collections, json, math, statistics, sys

def validate(path):
    counts=collections.Counter();calls={};ticks={};last_tick={};last_begin={};intervals=collections.defaultdict(list)
    sampled=set();thin_aux=False;last_flags={}
    found={'player':0,'enemy':0,'damage_pairs':0};errors=[];warnings=[];frequency=0;last_seq=0;stats={};health={};damages=0;max_snapshot=0
    scenes={};locations=collections.Counter();scene_names=collections.Counter();snapshot_flags=collections.Counter();damage_pairs_by_argc=collections.Counter()
    def warn(s):
        if s not in warnings:warnings.append(s)
    def error(s):
        if len(errors)<20:errors.append(s)
    with open(path,'r',encoding='utf-8') as f:
        for line_no,line in enumerate(f,1):
            try:e=json.loads(line)
            except (ValueError,UnicodeError):error(f'Invalid JSON at line {line_no} (possibly an unflushed tail)');continue
            k=e.get('event','?');counts[k]+=1
            if k=='session':
                frequency=e.get('qpc_frequency',0)
                thin_aux=e.get('auxiliary_ticks') is False
                sampled=set(e.get('compact_copy',{}).get('sampled_contexts',[]))
            seq=e.get('seq')
            if seq is not None:
                if seq!=last_seq+1:error(f'Sequence gap at line {line_no}')
                last_seq=seq
            c=e.get('context');t=e.get('tick');key=(c,t)
            if k=='disabled':error('DLL disabled: '+e.get('reason','unknown'))
            elif k=='tick_begin':
                sampled_gap=(thin_aux or c in sampled) and last_flags.get(c)==0 and t>last_tick.get(c,t)+1
                if c in last_tick and t!=last_tick[c]+1 and not sampled_gap:warn('Tick gap/repeated tick; inspect dropped records and multiple-advance diagnostics')
                old=last_tick.get(c)
                if old is not None and t>old+1:ticks.pop((c,old),None)
                last_tick[c]=t;last_flags[c]=e.get('flags')
                if c in last_begin and frequency and not sampled_gap:
                    dt=(e['qpc']-last_begin[c])/frequency
                    if dt>0 and len(intervals[c])<100000:intervals[c].append(dt)
                last_begin[c]=e['qpc'];ticks[key]={'player':0,'enemy':0}
                # Non-game roots have begins without snapshots; retain only a bounded history.
                old=(c,t-2);ticks.pop(old,None)
            elif k=='entity':
                role=e.get('role');props=e.get('properties',{})
                if key not in ticks:warn('Entity without retained tick_begin (warmup, record loss or malformed log)')
                else:ticks[key][role]=ticks[key].get(role,0)+1
                ok=all(props.get(p,{}).get('status')=='ok' and isinstance(props[p].get('value'),(int,float)) and not isinstance(props[p].get('value'),bool) and math.isfinite(props[p]['value']) for p in ('x','y','health'))
                if role=='enemy' and not e.get('uid'):ok=False;warn('Enemy has no UID: identity table exhausted or read failure')
                if ok and role in ('player','enemy'):found[role]+=1
                if props.get('active',{}).get('value') and props.get('health',{}).get('status')=='ok':health[(role,e.get('uid'))]=props['health'].get('value')
            elif k=='tick_end':
                location=e.get('location','unknown');locations[location]+=1;snapshot_flags[e.get('flags',0)]+=1
                scene_names[e.get('scene') or '(unavailable)']+=1
                if 'scene_id' in e and e['scene_id']:
                    state=scenes.get(c)
                    if not state or state['scene_id']!=e['scene_id'] or state['location']!=location:
                        error(f'Tick references missing or inconsistent scene state at line {line_no}')
                    elif any(e.get(field)!=state.get(field) for field in ('scene','scene_status')):
                        error(f'Tick scene name/status differs from its evidence at line {line_no}')
                if key not in ticks:warn('tick_end without tick_begin')
                else:
                    got=ticks.pop(key)
                    if got['player']+got.get('ally',0)!=e.get('players') or got['enemy']!=e.get('enemies'):warn('Entity count mismatch inside a snapshot (possibly dropped records)')
                incomplete=e.get('flags',0)
                # Map/menu/loading snapshots intentionally lack a gameplay world or enemy count.
                if location in ('map','other','loading'):incomplete&=~6
                if incomplete:warn('Some snapshots are incomplete; decode tick_end.flags in docs/LOG_FORMAT.md')
                if e.get('skipped_calls'):warn('Call budget exceeded in at least one tick')
                max_snapshot=max(max_snapshot,e.get('snapshot_qpc',0))
            elif k=='scene_state':
                sid=e.get('scene_id');location=e.get('location')
                if 'scene' in e and e['scene'] is not None and (not isinstance(e['scene'],str) or not e['scene']):error(f'Invalid scene name at line {line_no}')
                if 'scene_status' in e and e['scene_status'] not in ('unknown','loading','loaded'):error(f'Invalid scene status at line {line_no}')
                if not isinstance(sid,int) or sid<1 or (c in scenes and sid<=scenes[c]['scene_id']):
                    error(f'Invalid/repeated scene ID at line {line_no}')
                elif location not in ('map','level','loading','other','unknown'):
                    error(f'Invalid scene location at line {line_no}')
                else:scenes[c]=e
            elif k=='call_enter':
                if e['call_id'] in calls:error('Repeated call_id')
                calls[e['call_id']]=e
                if e.get('name')=='f_Damage':damages+=1
                if e.get('flags',0)&2:warn('Some argument lists were truncated to 12 values')
            elif k=='call_exit':
                enter=calls.pop(e['call_id'],None)
                if enter is None:warn('Call exit without entry')
                elif enter.get('name')=='f_Damage':
                    argc=enter.get('argc');args=enter.get('args',[])
                    if isinstance(argc,int) and argc==len(args) and all(a.get('status')=='ok' for a in args) and e.get('return',{}).get('status')=='ok':
                        damage_pairs_by_argc[argc]+=1
                        if argc==6:found['damage_pairs']+=1
            elif k in ('stats','stopped','stopped_callbacks_pending'):stats=e
            elif k=='diagnostic':warn('Diagnostic: '+e.get('message','unknown'))
    if not counts['session'] or not frequency:error('Missing session/QPC frequency')
    if not counts['hooks_installed']:error('No successful hook installation')
    if calls:warn(f'{len(calls)} unmatched call entries (abrupt exit or dropped records)')
    if not counts['stopped']:warn('No clean stop marker; the last buffered records may be absent')
    for name in ('dropped_records','read_faults','thread_skips','context_overflow','unscoped_advances','file_errors','rng_dropped','rng_read_faults','rng_overlaps','rng_descriptor_mismatches','rng_file_errors'):
        if stats.get(name):warn(f'{name}={stats[name]}')
    timing={str(c):{'sample_intervals':len(v),'median_ms':round(statistics.median(v)*1000,4),'median_hz':round(1/statistics.median(v),3)} for c,v in intervals.items() if v}
    milestone=all(found.values())
    return {'events':dict(counts),'milestone_evidence':found,'milestone_present':milestone,'damage_entries':damages,
        'complete_damage_pairs_by_argc':dict(damage_pairs_by_argc),'snapshot_locations':dict(locations),'snapshot_scenes':dict(scene_names),'snapshot_flags':dict(snapshot_flags),
        'cadence_by_context':timing,'max_snapshot_ms':max_snapshot*1000/frequency if frequency else None,'errors':errors,'warnings':warnings,
        'limits':'Scene classification, gameplay state, alias coverage and pooled lifetimes require comparison with a live test/video. Snapshot cost excludes other observer work. This is not an anti-cheat verdict.'}

def main():
    p=argparse.ArgumentParser();p.add_argument('log');p.add_argument('--require-milestone',action='store_true');a=p.parse_args()
    result=validate(a.log);print(json.dumps(result,indent=2))
    if result['errors']:return 1
    if a.require_milestone and not result['milestone_present']:return 2
    return 0
if __name__=='__main__':sys.exit(main())

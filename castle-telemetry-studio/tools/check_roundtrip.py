#!/usr/bin/env python3
"""Check a local legacy capture's lossless conversion, extraction and splitting.
Requires a built Studio CLI. Does not ship or upload your recording.
"""
import argparse,hashlib,json,subprocess,tempfile
from pathlib import Path
p=argparse.ArgumentParser(description=__doc__);p.add_argument('--studio',required=True,type=Path);p.add_argument('jsonl',type=Path);p.add_argument('--rng',type=Path);a=p.parse_args()
studio=str(a.studio.resolve());source=a.jsonl.resolve();rng=(a.rng or source.with_suffix('.rng')).resolve()
def digest(path):
 h=hashlib.sha256()
 with path.open('rb') as f:
  for chunk in iter(lambda:f.read(1048576),b''):h.update(chunk)
 return h.hexdigest()
def run(*args):return subprocess.check_output([studio,*map(str,args)],text=True)
with tempfile.TemporaryDirectory(prefix='castle-telemetry-check-') as temp:
 d=Path(temp);combined=d/'combined.cctlog';args=['convert',source,'--output',combined]
 if rng.is_file():args+=['--rng',rng]
 run(*args);summary=json.loads(run('inspect',combined));extracted=d/'extracted';run('extract',combined,'--output',extracted)
 assert digest(source)==digest(extracted/'session.jsonl')
 if rng.is_file():assert digest(rng)==digest(extracted/'session.rng')
 parts=d/'parts';limit=max(129,combined.stat().st_size//3+128);run('split',combined,'--output',parts,'--limit',limit)
 pieces=sorted(parts.glob('*.cctpart'));assert pieces and all(p.stat().st_size<=limit for p in pieces)
 joined=d/'joined.cctlog';run('join',pieces[-1],'--output',joined);assert digest(combined)==digest(joined)
 summary['roundtrip']='byte-exact';summary['compressed_bytes']=combined.stat().st_size;summary['parts_tested']=len(pieces)
 print(json.dumps(summary,indent=2))

#!/usr/bin/env python3
"""Read CCTRNG01, check native MT continuity, inspect random(n), or recover a state.
Standard library only. This checks capture consistency, not cheating or run validity.
"""
import argparse,collections,hashlib,json,math,struct,sys

HEADER=struct.Struct('<8sIIQII32s');RECORD=struct.Struct('<4Q24I')
KINDS={1:'state',2:'state_words',3:'draw',4:'seed',5:'random_n',6:'tick_begin',7:'tick_end',8:'end',9:'string_arg'}
EXE='c3c9e0aa7a59dc390841c80c63f894719a8618d6ac4cd786ea84c148eac2f75e'
SCOPED,FAULT,CONCURRENT,ARG_OK,RESULT_OK,BOUND,UNDEFINED,DESCRIPTOR,INCOMPLETE=1,2,4,8,16,32,64,128,256
INITIALIZING=512
def u64(d,i):return d[i]|(d[i+1]<<32)
def signed(x):return x if x<0x80000000 else x-0x100000000

class MTState:
    """Independent model of the instructions at the profiled MT seed/next RVAs."""
    def __init__(self,words,index):
        if len(words)!=624 or not 0<=index<=625:raise ValueError('Invalid MT state')
        self.words=list(words);self.index=index
    @classmethod
    def seeded(cls,seed):
        words=[seed&0xffffffff]
        for _ in range(623):words.append((69069*words[-1])&0xffffffff)
        return cls(words,624)
    def next(self):
        a=self.words
        if self.index>=624:
            if self.index==625:a=self.seeded(4357).words;self.words=a
            for i in range(624):
                joined=(a[i]&0x80000000)|(a[(i+1)%624]&0x7fffffff)
                a[i]=a[(i+397)%624]^(joined>>1)^(0x9908b0df if joined&1 else 0)
            self.index=0
        value=a[self.index];self.index+=1
        value^=value>>11;value^=(value<<7)&0x9d2c5680;value^=(value<<15)&0xefc60000
        return (value^(value>>18))&0xffffffff
    def snapshot(self):
        return {'index':self.index,'words':self.words[:],
                'sha256':hashlib.sha256(struct.pack('<625I',self.index,*self.words)).hexdigest()}

def value(tag,bits,obj=0,text=None):
    result={'type':tag,'raw_bits':f'0x{bits:08x}'}
    if tag==4:result['value']=signed(bits)
    elif tag==16:
        number=struct.unpack('<f',struct.pack('<I',bits))[0];result['value']=number if math.isfinite(number) else None
    elif tag==2:result['value']=bool(bits&255)
    elif tag==0x80000000:result['value']=None
    elif tag==8:result['name_id']=bits&65535;result['value']=text
    else:result['object']=f'0x{obj:08x}'
    return result

class Reader:
    def __init__(self):
        self.header={};self.counts=collections.Counter();self.sources=collections.Counter();self.by_context=collections.Counter()
        self.errors=[];self.warnings=[];self.last_seq=0;self.last_draw=0;self.model=None;self.pending={};self.raw_by_call={};self.strings={}
        self.checked_draws=0;self.checked_calls=0;self.checked_states=0;self.checked_ticks=0;self.ended=False;self.end_complete=False
        self.profile={};self.last_state_metadata={};self.last_record=None;self.discontinuous=False
        self.initialization_observations=0;self.legacy_initial_seed=False
    def warn(self,message):
        if message not in self.warnings:self.warnings.append(message)
    def error(self,message):
        if len(self.errors)<30:self.errors.append(message)
    def records(self,path):
        with open(path,'rb') as f:
            data=f.read(HEADER.size)
            if len(data)!=HEADER.size:raise ValueError('Missing RNG header')
            magic,version,size,freq,pid,_,digest=HEADER.unpack(data)
            if magic!=b'CCTRNG01' or version!=1 or size!=RECORD.size or not freq:raise ValueError('Unsupported RNG file format')
            self.header={'format':'CCTRNG01','record_bytes':size,'qpc_frequency':freq,'pid':pid,'exe_sha256':digest.hex()}
            if digest.hex()!=EXE:raise ValueError('Unsupported executable profile')
            while True:
                data=f.read(RECORD.size)
                if not data:break
                if len(data)!=RECORD.size:self.error('Partial final RNG record');break
                seq,qpc,tick,op,kind,flags,context,thread,*words=RECORD.unpack(data)
                r={'seq':seq,'qpc':qpc,'tick':tick if flags&SCOPED else None,'call_id':op,
                   'kind':KINDS.get(kind,'unknown'),'flags':flags,'context':context,'thread':thread,'data':words}
                self.consume(r);yield r
        if self.pending:self.warn('Incomplete full-state checkpoint at end of capture');self.discontinuous=True
        if self.raw_by_call or self.strings:self.warn('RNG calls without their final random(n) record');self.discontinuous=True
        if not self.ended:self.warn('No clean RNG end marker; the buffered tail may be absent')
    def consume(self,r):
        k=r['kind'];d=r['data'];flags=r['flags'];op=r['call_id'];self.counts[k]+=1;self.last_record=r
        if self.ended:self.error('Record after RNG end marker')
        if r['seq']!=self.last_seq+1:
            self.error(f"RNG sequence gap/order error before {r['seq']}");self.model=None;self.raw_by_call.clear();self.strings.clear();self.pending.clear();self.discontinuous=True
        self.last_seq=r['seq']
        if flags&INITIALIZING:
            if k not in ('state','state_words','seed') or self.counts['draw'] or self.counts['random_n'] or self.counts['seed']>1:
                self.error('Initialization flag outside initial seed/checkpoint scope')
            if k in ('state','seed'):self.initialization_observations+=1
            if k=='state' and (d[0] not in (624,625) or d[2] or d[4] or d[5] not in (1,3)):
                self.error('Invalid initializing checkpoint metadata')
            if k=='seed' and (d[0:4]!=[1234567,625,624,0x10c42c] or any(d[4:8])):
                self.error('Initializing seed does not match the guarded native constructor')
        if flags&(FAULT|CONCURRENT|DESCRIPTOR):
            self.warn('RNG read, concurrency, or descriptor warning: complete coverage is unproven');self.discontinuous=True
            if flags&(FAULT|CONCURRENT):self.model=None
        if k=='state':
            if d[6]!=624 or op in self.pending:self.error('Invalid or repeated checkpoint header')
            self.pending[op]={'words':[None]*624,'record':r}
        elif k=='state_words':
            pending=self.pending.get(op)
            if not pending:self.error(f'Orphan RNG checkpoint chunk at {r["seq"]}');return
            offset=d[0]
            if offset>=624 or offset%19:self.error('Invalid checkpoint offset');return
            n=min(19,624-offset)
            if any(x is not None for x in pending['words'][offset:offset+n]):self.error('Repeated checkpoint chunk');return
            pending['words'][offset:offset+n]=d[1:n+1]
            if all(x is not None for x in pending['words']):
                head=pending['record'];meta=head['data'];words=pending['words'];del self.pending[op]
                if meta[0]>625:self.error('Invalid native MT index');return
                if not head['flags']&(FAULT|CONCURRENT):
                    if self.model:
                        if self.model.index!=meta[0] or self.model.words!=words:self.error(f'MT checkpoint mismatch at {head["seq"]}')
                        else:self.checked_states+=1
                    self.model=MTState(words,meta[0]);self.last_state_metadata={'checkpoint_id':op,'native_calls':meta[1],'seed':meta[3],'mask':meta[4]}
        elif k=='seed':
            if flags&DESCRIPTOR and d[:4]==[1234567,625,624,0x10c42c] and not any(d[4:8]) and not self.counts['draw'] and self.counts['seed']==1:
                self.legacy_initial_seed=True
            if not flags&(FAULT|CONCURRENT):self.model=MTState.seeded(d[0])
            self.last_state_metadata.update(native_calls=d[4],descriptor=f'0x{d[5]:08x}',seed=d[6],mask=d[7])
            if d[2]!=624:self.error('MT seed did not leave index 624');self.model=None
        elif k=='draw':
            self.last_state_metadata.update(native_calls=d[7],descriptor=f'0x{d[4]:08x}',seed=d[14],mask=d[5])
            ordinal=u64(d,8)
            if ordinal!=self.last_draw+1:self.warn('Native draw ordinal gap/order change');self.discontinuous=True
            self.last_draw=ordinal;self.sources[{0:'native',1:'random_n',2:'math_random'}.get(d[10],'unknown')]+=1
            if not self.model:
                self.warn('A raw RNG draw has no preceding readable full state or seed');self.discontinuous=True
            if self.model and not flags&(FAULT|CONCURRENT):
                # Lazy initialization performs a nested seed before the enclosing draw returns.
                if self.model.index!=d[1] and not (d[1]==625 and self.model.index==624):
                    self.error(f'MT pre-index mismatch at {r["seq"]}');self.model=None
            if self.model and not flags&(FAULT|CONCURRENT):
                expected=self.model.next()
                if expected!=d[0] or self.model.index!=d[2]:self.error(f'MT output/post-index mismatch at {r["seq"]}');self.model=None
                else:self.checked_draws+=1
            if op:self.raw_by_call.setdefault(op,[]).append(r)
        elif k=='string_arg':
            blob=struct.pack('<18I',*d[2:]);self.strings[op]=blob.split(b'\0',1)[0].decode('latin1') if d[1] else None
            if d[1]!=1:self.warn('A random(n) string argument was unreadable or truncated');self.discontinuous=True
        elif k=='random_n':
            self.last_state_metadata.update(native_calls=d[13],mask=d[14])
            raw=self.raw_by_call.pop(op,[]);text=self.strings.pop(op,None)
            self.by_context[str(r['context'])]+=1
            if len(raw)!=d[9]:self.error(f'Unpaired raw draws for random(n) call {op}')
            known=bool(flags&BOUND);undefined=bool(flags&UNDEFINED)
            if flags&(ARG_OK|RESULT_OK)!=(ARG_OK|RESULT_OK):
                self.warn('A random(n) argument or result is missing');self.discontinuous=True
            if flags&RESULT_OK and (d[5]!=4 or d[4]!=0):self.error(f'Invalid random(n) return representation in call {op}')
            if flags&ARG_OK and flags&RESULT_OK and not flags&(FAULT|CONCURRENT):
                if undefined or (known and d[8]<=1):
                    if d[6]!=0 or d[9]!=0:self.error(f'Invalid no-draw random(n) result in call {op}')
                    else:self.checked_calls+=1
                elif known:
                    if len(raw)!=1 or d[6]!=(raw[0]['data'][0]&d[14])%d[8]:self.error(f'Bounded RNG result mismatch in call {op}')
                    else:self.checked_calls+=1
            r['decoded']={'event':'random_n','seq':r['seq'],'qpc':r['qpc'],'context':r['context'],'tick':r['tick'],
                'call_id':op,'parent_as_call':u64(d,16),'vm':f'0x{d[0]:08x}','function':f'0x{d[15]:08x}',
                'argument':value(d[2],d[3],d[1],text),'converted_n':signed(d[7]) if known else None,
                'conversion_source':'verified_native_primitive_rule' if known else 'undefined_bypass' if undefined else 'not_decoded',
                'effective_bound':d[8] if known else None,'result':value(d[5],d[6],d[4]),'draws':d[9],
                'raw_outputs':[x['data'][0] for x in raw],'mt_index_before':d[10],'mt_index_after':d[11],'flags':flags}
        elif k in ('tick_begin','tick_end'):
            self.last_state_metadata.update(native_calls=d[1],seed=d[2],mask=d[3],descriptor=f'0x{d[8]:08x}')
            if self.model and not flags&(FAULT|CONCURRENT):
                if self.model.index!=d[0]:self.error(f'RNG tick-state index mismatch at {r["seq"]}');self.model=None
                else:self.checked_ticks+=1
        elif k=='end':
            self.ended=True;self.end_complete=not bool(flags&INCOMPLETE)
            if u64(d,0)!=self.counts['draw'] or u64(d,2)!=self.counts['random_n'] or u64(d,4)!=self.counts['seed']:
                self.error('Final RNG counts do not match the received records')
            if flags&INCOMPLETE:self.warn('DLL marked the RNG capture incomplete')
            if any(d[6:11]):self.warn('Final counters report dropped, unreadable, concurrent, or unsupported RNG observations');self.end_complete=False
            if self.legacy_initial_seed:
                self.warn('First seed matches the known constructor before descriptor publication; the older capture warning and incomplete marker are retained')
            if d[11]!=self.initialization_observations:self.error('Final initialization count does not match records')
            self.profile={'samples':u64(d,12),'helper_qpc_total':u64(d,14),'helper_qpc_max':u64(d,16),
                          'scope':'sampled MT and random(n) observer helpers; excludes original RNG, wrapper/FP-save cost, periodic checkpoints and writer'}
        elif k=='unknown':self.error('Unknown RNG record kind')
    def summary(self):
        return {'header':self.header,'records':dict(self.counts),'draw_sources':dict(self.sources),'random_calls_by_context':dict(self.by_context),
            'verified_raw_outputs':self.checked_draws,'verified_random_calls':self.checked_calls,'verified_checkpoint_matches':self.checked_states,
            'verified_tick_indices':self.checked_ticks,'clean_end':self.ended,'complete':self.ended and self.end_complete and not self.discontinuous and not self.errors,
            'initialization_observations':self.initialization_observations,'legacy_initial_seed_observed':self.legacy_initial_seed,
            'sampled_helper_cost':self.profile,'errors':self.errors,'warnings':self.warnings,
            'limits':'State is recoverable within continuous verified segments after hooks start. External RNG writes, alternate generators, concurrency, gaps and a lost tail limit coverage.'}

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('file');p.add_argument('--calls',action='store_true')
    p.add_argument('--context',type=int);p.add_argument('--tick',type=int);p.add_argument('--state-at-seq',type=int)
    p.add_argument('--state-at-tick',type=int);p.add_argument('--phase',choices=['begin','end'],default='end')
    p.add_argument('--require-complete',action='store_true');a=p.parse_args();reader=Reader();selected=None
    if a.state_at_tick is not None and a.context is None:p.error('--state-at-tick requires --context')
    try:
        for r in reader.records(a.file):
            if a.calls and r['kind']=='random_n' and (a.context is None or a.context==r['context']) and (a.tick is None or a.tick==r['tick']):
                print(json.dumps(r['decoded']))
            match=(a.state_at_seq is not None and r['seq']==a.state_at_seq) or (a.state_at_tick is not None and r['kind']=='tick_'+a.phase and r['context']==a.context and r['tick']==a.state_at_tick)
            if match:selected={'record':{k:r[k] for k in ('seq','kind','context','tick','qpc')},'state':reader.model.snapshot() if reader.model else None,'engine':reader.last_state_metadata.copy()}
    except (OSError,ValueError,struct.error) as exc:print(str(exc),file=sys.stderr);return 1
    if a.state_at_seq is not None or a.state_at_tick is not None:
        print(json.dumps(selected,indent=2))
        if reader.errors or reader.warnings:print(json.dumps(reader.summary()),file=sys.stderr)
        if not selected or not selected['state']:return 2
    elif not a.calls:print(json.dumps(reader.summary(),indent=2))
    elif reader.errors or reader.warnings:print(json.dumps(reader.summary()),file=sys.stderr)
    return 1 if reader.errors else 2 if a.require_complete and not reader.summary()['complete'] else 0
if __name__=='__main__':sys.exit(main())

#!/usr/bin/env python3
"""Execute compiled RNG hooks + supplied game routines in Unicorn.
OS/CRT I/O is stubbed, TLS/queue are synthetic. Not a Windows gameplay test.
Requires pefile, unicorn and llvm-nm. No game or TAS-tool code is redistributed.
"""
import argparse,hashlib,json,re,struct,subprocess
from pathlib import Path
import pefile
from unicorn import Uc,UC_ARCH_X86,UC_MODE_32,UC_HOOK_CODE
from unicorn.x86_const import *
from rng_log import MTState,Reader,HEADER,RECORD,EXE
p=argparse.ArgumentParser();p.add_argument('--exe',required=True);p.add_argument('--text',required=True)
p.add_argument('--dll',required=True);p.add_argument('--nm',required=True);p.add_argument('--output',required=True);a=p.parse_args()
exe=Path(a.exe).read_bytes();assert hashlib.sha256(exe).hexdigest()==EXE
symbols={parts[2]:int(parts[0],16) for line in subprocess.check_output([a.nm,a.dll],text=True).splitlines() if len(parts:=line.split())==3 and all(c in '0123456789abcdefABCDEF' for c in parts[0])}
dump=subprocess.check_output(['objdump','--dwarf=info',a.dll+'.debug'],text=True)
entries=list(re.finditer(r'^ <(\d+)><[0-9a-f]+>:.*$',dump,re.M))
def layout(name):
    for i,m in enumerate(entries[:-1]):
        body=dump[m.start():entries[i+1].start()]
        if 'DW_TAG_structure_type' not in body or not re.search(r'DW_AT_name\s*:.*: '+name+r'\n',body):continue
        fields={};depth=int(m[1])
        for j in range(i+1,len(entries)-1):
            child=entries[j]
            if int(child[1])<=depth:break
            text=dump[child.start():entries[j+1].start()]
            if int(child[1])==depth+1 and 'DW_TAG_member' in text:
                label=re.search(r'DW_AT_name\s*:.*: (\w+)\n',text);offset=re.search(r'DW_AT_data_member_location:\s*(0x[0-9a-f]+|\d+)',text)
                if label and offset:fields[label[1]]=int(offset[1],0)
        return fields
    raise AssertionError('Missing compiler layout: '+name)
context_layout,frame_layout=layout('Context'),layout('Frame')

def run(base,mode):
    u=Uc(UC_ARCH_X86,UC_MODE_32);DLL=0x20000000;QUEUE=0x05000000;DATA=0x05300000;API=0x05400000;STACK=0x06000000;STOP=0x07000000
    SP=STACK+0xff000
    for addr,size in [(0,0x10000),(QUEUE,0x230000),(DATA,0x20000),(API,0x10000),(STACK,0x100000),(STOP,0x1000)]:u.mem_map(addr,size)
    u.reg_write(UC_X86_REG_CR4,u.reg_read(UC_X86_REG_CR4)|0x200);u.reg_write(UC_X86_REG_MXCSR,0x1f80)
    def w(addr,*v):u.mem_write(addr,struct.pack('<'+'I'*len(v),*v))
    def r(addr,n=1):return struct.unpack('<'+'I'*n,u.mem_read(addr,4*n))
    game=pefile.PE(data=exe);image=bytearray(game.get_memory_mapped_image());text=Path(a.text).read_bytes();image[0x1000:0x1000+len(text)]=text
    for block in game.DIRECTORY_ENTRY_BASERELOC:
        for e in block.entries:
            if e.type==3:struct.pack_into('<I',image,e.rva,(struct.unpack_from('<I',image,e.rva)[0]+base-game.OPTIONAL_HEADER.ImageBase)&0xffffffff)
    u.mem_map(base,(len(image)+4095)&~4095);u.mem_write(base,bytes(image))
    dll=pefile.PE(a.dll);preferred=dll.OPTIONAL_HEADER.ImageBase;dll.relocate_image(DLL)
    u.mem_map(DLL,(dll.OPTIONAL_HEADER.SizeOfImage+4095)&~4095);u.mem_write(DLL,bytes(dll.get_memory_mapped_image()))
    def symbol(name):return DLL+symbols[name]-preferred
    imports={}
    for library in dll.DIRECTORY_ENTRY_IMPORT:
        for entry in library.imports:
            name=entry.name.decode() if entry.name else str(entry.ordinal);address=API+len(imports)*16
            imports[address]=name;w(entry.address,address)
    # Native Windows static TLS access uses fs:[0x2c] -> slots[tls_index].
    w(0,0xffffffff);w(0x2c,DATA);w(DATA,DATA+0x100);w(dll.DIRECTORY_ENTRY_TLS.struct.AddressOfIndex,0)
    tls=dll.DIRECTORY_ENTRY_TLS.struct;u.mem_write(DATA+0x100,bytes(u.mem_read(tls.StartAddressOfRawData,tls.EndAddressOfRawData-tls.StartAddressOfRawData)))
    queue=bytearray(0x220080)
    for i in range(16384):struct.pack_into('<I',queue,i*136,i)
    u.mem_write(QUEUE,bytes(queue));w(symbol('__ZN2ctL9rng_queueE'),QUEUE);w(symbol('__ZN2ctL8rng_baseE'),base)
    u.mem_write(symbol('__ZN2ct7enabledE'),b'\1');w(symbol('__ZN2ct13qpc_frequencyE'),10000000,0)
    # Same instruction boundaries used by a five-byte entry detour, with a
    # relocated jump back. No calls are replaced with a Python RNG model.
    patches=[(0xfc100,5,'__ZN2ctL9hook_nextEv','__ZN2ctL13original_nextE'),
             (0xfc0c0,6,'__ZN2ctL9hook_seedEj','__ZN2ctL13original_seedE'),
             (0x1116e0,7,'__ZN2ctL11hook_randomEPvS0_S0_S0_@16','__ZN2ctL15original_randomE')]
    for i,(rva,length,hook,original) in enumerate(patches):
        trampoline=DATA+0x1000+i*0x100;address=base+rva
        u.mem_write(trampoline,bytes(u.mem_read(address,length))+b'\xe9'+struct.pack('<i',address+length-(trampoline+length+5)))
        w(symbol(original),trampoline);u.mem_write(address,b'\xe9'+struct.pack('<i',symbol(hook)-address-5)+b'\x90'*(length-5))
    clock=10000000;last_error=0x12345678;output=bytearray(HEADER.pack(b'CCTRNG01',1,128,10000000,123,0,bytes.fromhex(EXE)))
    def stub(uc,ip,size,user):
        nonlocal clock,last_error
        name=imports[ip];sp=uc.reg_read(UC_X86_REG_ESP);ret=r(sp)[0];args=lambda n:r(sp+4,n)
        count=0;std=True;result=0
        if name=='QueryPerformanceCounter':clock+=10;u.mem_write(args(1)[0],struct.pack('<Q',clock));count=1;result=1
        elif name=='GetCurrentThreadId':result=77
        elif name=='GetLastError':result=last_error
        elif name=='SetLastError':last_error=args(1)[0];count=1
        elif name in ('memcpy','memmove'):
            dest,src,n=args(3);u.mem_write(dest,bytes(u.mem_read(src,n)));result=dest;std=False
        elif name=='memset':
            dest,value,n=args(3);u.mem_write(dest,bytes([value&255])*n);result=dest;std=False
        elif name=='fwrite':
            ptr,size,n,handle=args(4);assert handle==0x777;output.extend(u.mem_read(ptr,size*n));result=n;std=False
        elif name in ('fflush','fclose'):assert args(1)[0]==0x777;std=False
        else:raise AssertionError('Unexpected API '+name)
        uc.reg_write(UC_X86_REG_EAX,result);uc.reg_write(UC_X86_REG_ESP,sp+4+(count*4 if std else 0));uc.reg_write(UC_X86_REG_EIP,ret)
    u.hook_add(UC_HOOK_CODE,stub,begin=API,end=API+0xffff)
    def invoke(address,args=(),cleanup=0):
        w(SP,STOP,*args);u.reg_write(UC_X86_REG_ESP,SP);u.reg_write(UC_X86_REG_EFLAGS,0x202)
        regs={UC_X86_REG_EBX:0x11223344,UC_X86_REG_ESI:0x22334455,UC_X86_REG_EDI:0x33445566,UC_X86_REG_EBP:0x44556677}
        for reg,value in regs.items():u.reg_write(reg,value)
        before_error=last_error
        u.emu_start(address,STOP,count=2000000)
        assert u.reg_read(UC_X86_REG_EIP)==STOP
        assert u.reg_read(UC_X86_REG_ESP)==SP+4+cleanup
        assert all(u.reg_read(reg)==value for reg,value in regs.items()),'Nonvolatile register changed'
        assert last_error==before_error,'Last-error state changed'
        return u.reg_read(UC_X86_REG_EAX)
    descriptor=DATA+0x2000;vm=DATA+0x4000;scene=DATA+0xf000;state=scene+0x108;operand=DATA+0x11000
    w(base+0x3912a8,descriptor if mode=='published' else 0);w(descriptor,0,0x7fffffff,base+0xfc100,base+0xfc0c0);w(base+0x39126c,0)
    w(base+0x25a1e0,625);u.mem_write(base+0x3a6670,bytes(2496));model=MTState([0]*624,625)
    w(vm+0x5c,scene);w(scene+0x104,vm,vm)
    def same_state():
        assert r(base+0x25a1e0)[0]==model.index
        assert list(r(base+0x3a6670,624))==model.words
    if mode=='initializing':
        # Execute the actual constructor's seed-and-publish sequence. Its global
        # descriptor remains null throughout the original seed call and hooks.
        u.reg_write(UC_X86_REG_ESP,SP);u.reg_write(UC_X86_REG_EBP,SP-0x100)
        u.reg_write(UC_X86_REG_EDI,descriptor);before_error=last_error
        u.emu_start(base+0x10c407,base+0x10c451,count=2000000)
        assert u.reg_read(UC_X86_REG_EIP)==base+0x10c451
        assert u.reg_read(UC_X86_REG_ESP)==SP and last_error==before_error
        assert r(base+0x3912a8)==(descriptor,)
        assert r(descriptor,4)==(1234567,0x7fffffff,base+0xfc100,base+0xfc0c0)
        model=MTState.seeded(1234567);same_state()
    elif mode=='unexpected_null':
        # Same seed/index/null pointer, but outside the verified constructor.
        # This must still produce descriptor warnings and an incomplete end.
        assert invoke(base+0xfc0c0,[1234567])==624
        model=MTState.seeded(1234567);same_state();w(base+0x3912a8,descriptor)
    # Lazy seed, twist boundaries and the original raw return value.
    for _ in range(1300):assert invoke(base+0xfc100)==model.next();same_state()
    for seed in (0,1,0xffffffff,0x12345678):
        assert invoke(base+0xfc0c0,[seed])==624;model=MTState.seeded(seed);same_state()
        for _ in range(20):assert invoke(base+0xfc100)==model.next();same_state()
    cases=[(4,0,None),(4,1,1),(4,7,7),(4,0xfffffffe,0xfffffffe),(16,0x40dfae14,6),
           (16,0xbf400000,0),(16,0xc0333333,0xfffffffe),(16,0x7fc00000,0x80000000),
           (0x80000000,0,None),(0,0,0),(2,255,255)]
    context=symbol('__ZN2ctL8contextsE');frame=DATA+0x12100;origin=DATA+0x12000
    w(context+context_layout['vm'],vm);w(context+context_layout['id'],10)
    w(context+context_layout['tick'],123,0);w(context+context_layout['parent_call'],88,0)
    w(frame+frame_layout['context'],context);u.mem_write(frame+frame_layout['advanced'],b'\1')
    tls_frame=DATA+0x100+symbol('__ZN2ctL13current_frameE')-tls.StartAddressOfRawData;w(tls_frame,frame)
    u.mem_write(origin,struct.pack('<QQIB3x',123,88,10,1));clock+=10000000
    # Exercise the compiled Key.isDown hook with the original AS argument conversion
    # and result writer. The provider's device answer is synthetic (no networking).
    w(symbol('__ZN2ctL12original_keyE'),base+0x124cf0)
    provider=DATA+0x15000;vtable=DATA+0x16000;key_arg=DATA+0x17000;key_args=DATA+0x17100;key_result=DATA+0x17200;answer=DATA+0x18000
    w(vm,provider);w(provider,vtable);w(vtable+12,answer);w(key_args,key_arg)
    inp=context+context_layout['input'];input_layout=layout('InputBits')
    for held in (True,False):
        w(vtable+12,answer+int(held)*16)
        u.mem_write(answer+int(held)*16,bytes([0xb0,int(held),0xc2,4,0]))
        w(key_arg,0,4,0,65);w(key_result,0,0x80000000,0,0)
        u.reg_write(UC_X86_REG_ECX,DATA+0x19000)
        invoke(symbol('@_ZN2ctL8hook_keyEPvS0_S0_jiS0_S0_S0_@32'),[vm,8,1,key_args,key_result,0],24)
        assert r(key_result,4)==(0,2,0,int(held)), (hex(base),held,r(key_result,4))
        off=input_layout['queried_true' if held else 'queried_false']
        assert r(inp+off+8)[0]&1
    assert r(inp+input_layout['queries'])[0]==2
    assert r(inp+input_layout['invalid'])[0]==0
    invoke(symbol('__ZN2ct8rng_tickERKNS_9RngOriginEb'),[origin,1])
    checked=0
    for iteration in range(24):
        mask=0x7fffffff if iteration<12 else 0xffff;w(descriptor+4,mask)
        for tag,bits,converted in cases:
            w(vm+0x4304,1);w(vm+0x2f64,operand);w(operand,0,tag,0,bits)
            bound=converted or 1;expected=(model.next()&mask)%bound if tag!=0x80000000 and bound>1 else 0
            assert invoke(base+0x1116e0,[state,0,0,0],16)==0
            assert r(operand,4)==(0,4,0,expected) and r(vm+0x4304)==(1,);same_state();checked+=1
    for i in range(32):
        mask=(0x7fffffff,0xffff,0xffffffff)[i%3];w(descriptor+4,mask)
        raw=model.next();invoke(base+0xfc240)
        f32=lambda x:struct.unpack('<f',struct.pack('<f',x))[0]
        expected=struct.unpack('<I',struct.pack('<f',f32(f32(raw&mask)/f32(mask))))[0]
        assert u.reg_read(UC_X86_REG_XMM0)&0xffffffff==expected;same_state()
    invoke(symbol('__ZN2ct8rng_tickERKNS_9RngOriginEb'),[origin,0]);w(tls_frame,0)
    for _ in range(3):assert invoke(base+0xfc100)==model.next();same_state()
    w(symbol('__ZN2ctL8rng_fileE'),0x777);invoke(symbol('__ZN2ct10rng_finishEb'),[1])
    path=Path(a.output).with_name(Path(a.output).stem+f'-{base:x}-{mode}.rng');path.write_bytes(output)
    reader=Reader();records=list(reader.records(path));summary=reader.summary();assert not summary['errors'],summary
    assert summary['complete']==(mode!='unexpected_null'),summary
    assert summary['initialization_observations']==(3 if mode=='initializing' else 0),summary
    assert records[-1]['data'][10]==(3 if mode=='unexpected_null' else 0)
    assert summary['verified_random_calls']==checked
    assert all(r['context']==10 and r['tick']==123 and r['decoded']['parent_as_call']==88 for r in records if r['kind']=='random_n')
    assert all(r['tick'] is None for r in records if r['kind']=='draw' and r['data'][10]==0)
    return {'base':hex(base),'initialization_mode':mode,'status':'PASS','complete':summary['complete'],
            'initialization_observations':summary['initialization_observations'],'random_calls':checked,'raw_outputs':summary['verified_raw_outputs'],
            'checkpoints':summary['verified_checkpoint_matches'],'records':len(output[64:])//128,'file':str(path),
            'nonvolatile_registers_stack_and_last_error':'PASS','full_MT_state_and_Math_random_result':'PASS','scoped_and_unscoped_association':'PASS'}
results=[run(base,mode) for base in (0x400000,0x50000000) for mode in ('published','initializing','unexpected_null')]
print(json.dumps({'scope':'Compiled telemetry hooks and supplied native routines; synthetic queue/TLS; stubbed OS/CRT I/O; not live gameplay',
                  'dll_sha256':hashlib.sha256(Path(a.dll).read_bytes()).hexdigest(),'results':results},indent=2))

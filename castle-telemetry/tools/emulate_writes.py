#!/usr/bin/env python3
"""Execute compiled within-tick observer + supplied game routines in Unicorn.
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
p.add_argument('--dll',required=True);p.add_argument('--nm',required=True);a=p.parse_args()
exe=Path(a.exe).read_bytes();assert hashlib.sha256(exe).hexdigest()==EXE
symbols={parts[2]:int(parts[0],16) for line in subprocess.check_output([a.nm,a.dll],text=True).splitlines() if len(parts:=line.split())==3 and all(c in '0123456789abcdefABCDEF' for c in parts[0])}
dump=subprocess.check_output(['objdump','--dwarf=info',a.dll+'.debug'],text=True)
entries=list(re.finditer(r'^ <(\d+)><[0-9a-f]+>:.*$',dump,re.M))
def layout(name):
    for i,m in enumerate(entries[:-1]):
        body=dump[m.start():entries[i+1].start()]
        if 'DW_TAG_structure_type' not in body and 'DW_TAG_class_type' not in body or not re.search(r'DW_AT_name\s*:.*: '+name+r'\n',body):continue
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

def run(base):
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
    u.mem_write(symbol('__ZN2ct7enabledE'),b'\1')
    w(symbol('__ZN2ct13qpc_frequencyE'),10000000,0)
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
    # Resolve every C++ member using this build's DWARF. Run only in
    # synthetic memory, calling the actual DLL entry and game's setter.
    obj=DATA+0x10000;entries=obj+0x1000;cells=obj+0x1100;value=obj+0x1300
    w(obj,base+0x1ceb24,3,entries);w(obj+0x18,0x400);w(obj+0xe8,501)
    for i,(key,kind,bits) in enumerate([(3,4,123),(7,16,0x40200000),(8,2,1)]):
        w(entries+8*i,key,cells+12*i);w(cells+12*i,0,kind,bits)
    setter=r(base+0x1ceb24+16)[0]
    assert setter==base+0x11cff0
    w(symbol('__ZN2ctL12original_setE'),setter)
    hook=symbol('@_ZN2ctL8hook_setEPvS0_jPKNS_8RawValueE@16')
    frame=DATA+0x2000;life=DATA+0x3000;bucket=DATA+0x4000
    contexts=symbol('__ZN2ctL8contextsE');tables=symbol('__ZN2ctL14runtime_tablesE')
    w(DATA+0x100+symbol('__ZN2ctL13current_frameE')-tls.StartAddressOfRawData,frame)
    w(frame+frame_layout['context'],contexts);w(frame+frame_layout['advanced'],1)
    w(contexts+context_layout['tables'],tables);w(contexts+context_layout['tick'],82,0)
    u.mem_write(contexts+context_layout['game'],bytes([1]))
    fields=layout('RuntimeTables');cache=layout('IdentityCache');identity=layout('Identity')
    config=layout('Config');cfg=symbol('__ZN2ct6configE')
    u.mem_write(cfg+config['attributes']+layout('AttrConfig')['enabled'],bytes([1]))
    ids=tables+fields['identities'];w(ids+cache['buckets'],bucket);w(ids+cache['capacity'],1);w(ids+cache['used'],1)
    w(bucket,life);w(life+identity['object'],obj);w(life+identity['cookie'],501)
    w(life+identity['actor_tick'],81,0);w(life+identity['uid'],747,0)
    u.mem_write(tables+fields['sent_names'],b'\xff'*8192)
    journal=tables+fields['writes'];page=layout('TickWrites');row=layout('PropertyWrite');cell=layout('WriteCell')
    def set_value(slot,key,kind,bits):
        w(value,0,kind,0,bits);u.reg_write(UC_X86_REG_ECX,obj);u.reg_write(UC_X86_REG_EDX,0)
        invoke(hook,(key,value),8)
        got=r(cells+12*slot,3)
        assert got[1:]==(kind,bits),(got,key,bits)
    expected=[]
    for slot,key,kind,bits in [(2,8,2,0),(2,8,2,0),(0,3,4,0xfffffffd),(2,8,2,1),(1,7,16,0x3f800000),(0,3,4,123)]:
        before=r(cells+12*slot+8)[0];set_value(slot,key,kind,bits)
        if before!=bits:expected.append((key,kind,before,bits))
    assert r(journal+page['used'])[0]==len(expected),r(journal,4)
    # PropertyWrite is naturally aligned to 8. Confirm the resulting stride
    # with independently captured order, clocks, UID and values on every row.
    stride=(row['after']+cell['status']+1+7)&~7
    last=0
    for i,(key,kind,before,after) in enumerate(expected):
        item=journal+page['rows']+stride*i
        assert r(item+row['order'],2)==(i+1,0) and r(item+row['uid'],2)==(747,0)
        when=r(item+row['qpc'])[0];assert when>last;last=when
        assert r(item+row['key'])[0]&0xffff==key
        for field,num in [('before',before),('after',after)]:
            assert r(item+row[field]+cell['type'])[0]==kind
            assert r(item+row[field]+cell['bits'])[0]==num
    # Disabled fields, reused allocations and out-of-frame changes must
    # still reach the game, without being attributed to this actor.
    u.mem_write(cfg+config['attributes']+layout('AttrConfig')['enabled'],bytes([0]))
    w(cfg+config['prop_count'],0)
    set_value(2,8,2,0)
    u.mem_write(cfg+config['attributes']+layout('AttrConfig')['enabled'],bytes([1]))
    w(obj+0xe8,502);set_value(2,8,2,1)
    w(obj+0xe8,501);w(frame+frame_layout['advanced'],0);set_value(2,8,2,0)
    assert r(journal+page['used'])[0]==len(expected)
    return {'image':hex(base),'checked_rows':len(expected),'status':'PASS'}

print(json.dumps([run(0x400000),run(0x1200000)],indent=2))

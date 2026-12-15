#!/usr/bin/env python3
"""Exercise the supplied cc-plugins loader against compiled telemetry entrypoints.
Real x86 loader/plugin instructions, synthetic memory and stubbed Win32 APIs.
No worker thread is actually executed; this does not replace a Windows game test.
Requires pefile, unicorn, and llvm-nm. No supplied loader binary is redistributed.
"""
import argparse,hashlib,json,re,struct,subprocess
from pathlib import Path
import pefile
from unicorn import Uc,UC_ARCH_X86,UC_MODE_32,UC_HOOK_CODE
from unicorn.x86_const import *
p=argparse.ArgumentParser();p.add_argument('--loader',required=True);p.add_argument('--dll',required=True);p.add_argument('--old-dll');p.add_argument('--nm',required=True);a=p.parse_args()
loader_bytes=Path(a.loader).read_bytes()
assert hashlib.sha256(loader_bytes).hexdigest()=='d3e40bab0073e0aa6714d3b462293ec4c411c19d4d80a4b6aff172a0f75484ab'
LOADER=0x10000000;PLUGIN=0x20000000;STACK=0x03000000;SP=STACK+0x1f000;DATA=0x03100000;API=0x03200000;STOP=0x03300000

def run(path,old=False):
    plugin_name=Path(path).name
    u=Uc(UC_ARCH_X86,UC_MODE_32)
    for base,size in [(STACK,0x20000),(DATA,0x10000),(API,0x10000),(STOP,0x1000)]:u.mem_map(base,size)
    u.reg_write(UC_X86_REG_CR4,u.reg_read(UC_X86_REG_CR4)|0x200)
    def w(addr,*values):u.mem_write(addr,struct.pack('<'+'I'*len(values),*values))
    def r(addr,n=1):return struct.unpack('<'+'I'*n,u.mem_read(addr,n*4))
    def string(addr):
        out=bytearray()
        for i in range(1024):
            c=u.mem_read(addr+i,1)[0]
            if not c:return out.decode('ascii')
            out.append(c)
        raise AssertionError('Unterminated test string')
    api={};seq=[];initial=[];shutdown=[];pins=0;threads=0;frees=0;context=0
    objects={}
    for label,data,base in [('loader',loader_bytes,LOADER),('plugin',Path(path).read_bytes(),PLUGIN)]:
        pe=pefile.PE(data=data);preferred=pe.OPTIONAL_HEADER.ImageBase
        if preferred!=base:pe.relocate_image(base)
        u.mem_map(base,(pe.OPTIONAL_HEADER.SizeOfImage+4095)&~4095);u.mem_write(base,bytes(pe.get_memory_mapped_image()))
        objects[label]=(pe,preferred)
        for imp in pe.DIRECTORY_ENTRY_IMPORT:
            for item in imp.imports:
                name=item.name.decode() if item.name else 'ordinal_'+str(item.ordinal)
                target=API+len(api)*16;api[target]=name;w(item.address,target);u.mem_write(target,b'\xc3')
    exports={s.name.decode():PLUGIN+s.address for s in objects['plugin'][0].DIRECTORY_ENTRY_EXPORT.symbols if s.name}
    symbols=subprocess.check_output([a.nm,str(path)],text=True)
    match=re.search(r'^([0-9a-fA-F]+)\s+T\s+_DllMain@12$',symbols,re.M);assert match
    main=PLUGIN+int(match[1],16)-objects['plugin'][1]
    u.mem_write(DATA,b'C:\\Game\\\0')
    def callback(uc,ip,size,user):
        nonlocal pins,threads,frees,context
        if ip==exports.get('plugin_init'):
            context=r(r(uc.reg_read(UC_X86_REG_ESP)+4)[0],3);initial.append(context)
        if ip==exports.get('plugin_deinit'):
            shutdown.append(r(r(uc.reg_read(UC_X86_REG_ESP)+4)[0],3))
        if ip not in api:return
        name=api[ip];sp=uc.reg_read(UC_X86_REG_ESP);ret=r(sp)[0];v=lambda n:r(sp+4,n)
        count=0;result=1
        if name=='CreateThread':
            args=v(6);count=6;threads+=1;seq.append('create_thread');result=0x777
        elif name=='CreateEventW':
            assert v(4)==(0,1,0,0);count=4;result=0x779;seq.append('completion_event')
        elif name=='GetModuleHandleExW':
            flags,address,out=v(3);assert flags==5 and PLUGIN<=address<PLUGIN+objects['plugin'][0].OPTIONAL_HEADER.SizeOfImage
            count=3;pins+=1;seq.append('pin');w(out,PLUGIN)
        elif name=='CloseHandle':count=1
        elif name=='FindFirstFileA':
            pattern,find=v(2);assert string(pattern)=='C:\\Game\\plugins\\*.dll'
            count=2;result=0x123;u.mem_write(find,bytes(320));u.mem_write(find+44,plugin_name.encode('ascii')+b'\0')
        elif name=='FindNextFileA':count=2;result=0
        elif name=='FindClose':count=1
        elif name=='LoadLibraryA':
            assert string(v(1)[0])=='C:\\Game\\plugins\\'+plugin_name;count=1;result=PLUGIN;seq.append('load')
        elif name=='GetProcAddress':
            module,key=v(2);assert module==PLUGIN;count=2;result=exports.get(string(key),0);seq.append('get_'+string(key))
        elif name=='FreeLibrary':assert v(1)[0]==PLUGIN;count=1;frees+=1;seq.append('free')
        elif name=='WriteFile':
            handle,buffer,length,written,overlapped=v(5);count=5
            if written:w(written,length)
        elif name=='SetFilePointer':count=4;result=0
        elif name=='CreateFileA':count=7;result=0x888
        elif name=='OutputDebugStringW':raise AssertionError('Unexpected failure path')
        else:raise AssertionError('Unstubbed API called: '+name)
        uc.reg_write(UC_X86_REG_EAX,result);uc.reg_write(UC_X86_REG_ESP,sp+4+4*count);uc.reg_write(UC_X86_REG_EIP,ret)
    u.hook_add(UC_HOOK_CODE,callback)
    def invoke(addr,args,callee_words):
        w(SP,STOP,*args);u.reg_write(UC_X86_REG_ESP,SP);u.reg_write(UC_X86_REG_EFLAGS,0x202)
        u.emu_start(addr,STOP,count=300000)
        assert u.reg_read(UC_X86_REG_EIP)==STOP,hex(u.reg_read(UC_X86_REG_EIP))
        assert u.reg_read(UC_X86_REG_ESP)==SP+4+4*callee_words,'Stack cleanup mismatch'
        return u.reg_read(UC_X86_REG_EAX)
    assert invoke(main,[PLUGIN,1,0],3)==1
    attach_threads=threads
    # Actual loader enumeration function: cdecl(directory, executable_module).
    invoke(LOADER+0x1360,[DATA,0x400000],0)
    count=r(LOADER+0x320c)[0]
    if old:
        assert attach_threads==1 and threads==1 and count==0 and frees==1 and not initial
        return {'attach_started_worker':True,'required_export_missing':True,'loader_unloaded_plugin':True,'unsafe_unload_sequence_reproduced':True}
    assert attach_threads==0 and threads==1 and pins==1 and frees==0 and count==1
    assert initial==[(0x400000,DATA,PLUGIN)],initial
    assert seq.index('pin')<seq.index('create_thread')
    assert seq.index('completion_event')<seq.index('create_thread')
    # Duplicate init calls must not create additional workers.
    w(DATA+0x100,0x400000,DATA,PLUGIN);assert invoke(exports['plugin_init'],[DATA+0x100],1)==0
    assert threads==1 and pins==1
    # Actual loader teardown passes the same 12-byte shape with only self set.
    invoke(LOADER+0x16e0,[],0)
    assert shutdown==[(0,0,PLUGIN)] and frees==1 and r(LOADER+0x320c)==(0,)
    return {'attach_started_worker':False,'required_exports_accepted':True,'init_context':list(initial[0]),'stdcall_init_and_deinit_stack_balance':'PASS','pin_before_worker':'PASS','completion_event_before_worker':'PASS','duplicate_init_one_worker':'PASS','loader_registry_and_shutdown':'PASS'}
result={'scope':'Real loader/plugin instructions; stubbed OS calls; worker not executed; not a Windows game test',
        'loader_sha256':hashlib.sha256(loader_bytes).hexdigest(),
        'dll_sha256':hashlib.sha256(Path(a.dll).read_bytes()).hexdigest(),'fixed':run(a.dll)}
if a.old_dll:result['previous']=run(a.old_dll,True)
result['status']='PASS';print(json.dumps(result,indent=2))

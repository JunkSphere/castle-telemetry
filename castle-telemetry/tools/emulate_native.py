#!/usr/bin/env python3
"""Execute selected instructions from the supplied build against synthetic memory.
Requires pefile and unicorn; this is an ABI/layout check, not an in-game test.
--text is an unpacked .text section at preferred base (runtime relocations undone).
No executable image is included in this project.
"""
import argparse, struct, hashlib, json
from pathlib import Path
import pefile
from unicorn import Uc, UC_ARCH_X86, UC_MODE_32, UC_HOOK_CODE, UC_HOOK_MEM_INVALID
from unicorn.x86_const import *
p=argparse.ArgumentParser();p.add_argument('--exe',required=True);p.add_argument('--text',required=True);a=p.parse_args()
exe=Path(a.exe).read_bytes();assert hashlib.sha256(exe).hexdigest()=='c3c9e0aa7a59dc390841c80c63f894719a8618d6ac4cd786ea84c148eac2f75e'
pe=pefile.PE(data=exe);image=bytearray(pe.get_memory_mapped_image());text=Path(a.text).read_bytes();image[0x1000:0x1000+len(text)]=text
u=Uc(UC_ARCH_X86,UC_MODE_32);base=pe.OPTIONAL_HEADER.ImageBase
u.mem_map(base,0x490000);u.mem_write(base,bytes(image));u.mem_map(0,0x10000)
u.mem_map(0x1000000,0x20000);u.mem_map(0x2000000,0x20000);u.mem_map(0x3000000,0x1000)
STOP=0x3000000;SP=0x201f000
# SSE must be enabled when emulating instructions from this x86 binary.
u.reg_write(UC_X86_REG_CR4,u.reg_read(UC_X86_REG_CR4)|0x200)
def w(addr,*v):u.mem_write(addr,struct.pack('<'+'I'*len(v),*v))
def h(addr,v):u.mem_write(addr,struct.pack('<H',v))
def r(addr,n=1):return struct.unpack('<'+'I'*n,u.mem_read(addr,4*n))
def invoke(va,this,args):
    w(SP,STOP,*args);u.reg_write(UC_X86_REG_ESP,SP);u.reg_write(UC_X86_REG_ECX,this)
    u.reg_write(UC_X86_REG_EBP,0);u.reg_write(UC_X86_REG_EFLAGS,0x202)
    u.emu_start(va,STOP,count=200000)
    assert u.reg_read(UC_X86_REG_EIP)==STOP,hex(u.reg_read(UC_X86_REG_EIP))
    assert u.reg_read(UC_X86_REG_ESP)==SP+4*(1+len(args)), 'callee stack cleanup mismatch'
    return u.reg_read(UC_X86_REG_EAX)
obj=0x1000000;entries=obj+0x1000;cells=obj+0x1100;result=obj+0x1300;child=obj+0x1400
w(obj+4,6,entries);w(obj+0x18,0x400);w(child+0x18,0x400)
tests=[(3,4,123),(7,16,0x40200000),(8,2,1),(9,8,312),(10,1,0),(11,0x80000000,0)]
for i,(name,tag,bits) in enumerate(tests):h(entries+8*i,name);w(entries+8*i+4,cells+12*i);w(cells+12*i,child if tag==1 else 0,tag,bits)
for name,tag,bits in tests:
    w(result,0,0x80000000,0,0)
    assert invoke(0x51db60,obj,[name,result])&255==1
    actual=r(result,4);assert actual[1]==(0x400 if tag==1 else tag)
    assert actual[0]==(child if tag==1 else 0)
    assert actual[3]==bits
w(result,0,0x80000000,0,0);assert invoke(0x51db60,obj,[999,result])&255==0
# Both MovieClip and Scene use the same property setter. Exercise the
# actual virtual target on existing script-owned cells, including a
# round-trip back to the initial value. The game process is never opened.
for vt in (0x5ceb24,0x5cf324):
    w(obj, vt)
    setter=r(vt+0x10)[0]
    assert setter==0x51cff0 and r(vt+0x64)[0]==0x51bec0
    for i,(key,kind,initial,seq) in enumerate([(3,4,123,[0,9,123]),(7,16,0x40200000,[0x3f800000,0x40200000]),(8,2,1,[0,1,0,1]),(9,8,312,[14,312])]):
        for bits in seq:
            w(result,0,kind,0,bits)
            invoke(setter,obj,[key,result])
            observed=r(cells+12*i,3)
            assert observed[1:]==(kind,bits), (key,observed)
        assert r(cells+12*i,3)[2]==initial

# Test both short linear and larger binary sorted name-table search.
for count in [1,3,6]:
    w(obj+4,count,entries)
    for i,(name,_,_) in enumerate(tests[:count]):assert invoke(0x5156d0,obj+4,[name])==cells+12*i
    assert invoke(0x5156d0,obj+4,[999])==0
# Full custom dispatcher: integer argument is bound to register cell 1, then
# native ActionPush(register 1) + ActionReturn executes and fills Value.result.
vm=0x1004000;scene=0x1010000;func=0x1011000;code=0x1012000;arg=0x1012100;args=0x1012200;out=0x1012300;abort=0x1012400
state=scene+0x108;table=0x1012500;reg0=0x1012600;reg1=0x1012610
w(vm+0x58,scene,scene);w(scene+0x104,vm,vm);w(scene+0x18,0x40)
w(state+0x2c,1,table);h(table,0x7001);w(table+4,func)
w(func+0x18,0x200);w(func+0x2c,code,scene);h(func+0x2a,2);h(func+0x24,1)
u.mem_write(func+0x38,b'\x01');w(func+0x48,reg0,0,reg1)
w(reg0,0,0x80000000,0);w(reg1,0,0x80000000,0)
bytecode=bytes.fromhex('96 02 00 04 01 3e 00');u.mem_write(code,bytecode);h(func+0x22,len(bytecode))
w(arg,0,4,0,73);w(args,arg);w(out,0,0x80000000,0,0);w(abort,0)
bound=[]
def watch(u,address,size,data):
    if address==0x50f9d4:bound.append(r(reg1,3))
u.hook_add(UC_HOOK_CODE,watch,begin=0x50f9d4,end=0x50f9d4)
invoke(0x50f940,state,[0x7001,1,args,out,abort])
assert bound==[(0,4,73)],bound
assert r(out,4)==(0,4,0,73),r(out,4)
assert r(vm+0x2718)==(0,) and r(vm+0x2ea4)==(0,) and r(vm+0x4304)==(0,)
# Run the public MovieClip method used by the DLL hook, including native scope
# push/pop, fallback dispatch, SEH prologue and ret 0x18.
bound.clear();w(out,0,0x80000000,0,0)
invoke(0x51b2e0,scene,[vm,0x7001,1,args,out,abort])
assert bound==[(0,4,73)] and r(out,4)==(0,4,0,73)
assert r(vm+0x2718)==(0,) and r(vm+0x2ea4)==(0,) and r(vm+0x4304)==(0,)
# Text fields use a native string buffer independent of their AS properties.
# Run the original constructor and virtual text setters. Only allocation and
# free are stubbed for this fixture. No graphics or live UI is involved.
field,source,storage=0x4000000,0x4001000,0x4002000
u.mem_map(field,0x3000)
def text_heap(u,address,size,data):
    if address==0x4f6d90:
        assert u.reg_read(UC_X86_REG_EAX)<0x1000
        u.reg_write(UC_X86_REG_EAX,storage)
    elif address!=0x4f6df0:return
    stack=u.reg_read(UC_X86_REG_ESP)
    u.reg_write(UC_X86_REG_ESP,stack+4)
    u.reg_write(UC_X86_REG_EIP,r(stack)[0])
u.hook_add(UC_HOOK_CODE,text_heap,begin=0x4f6d90,end=0x4f6df0)
assert invoke(0x5260e0,field,[])==field
vt=r(field)[0]
assert vt==0x5cf3d8 and r(field+0x18)==(0x40000,)
for offset,encoding,width in ((0x84,'utf-16-le',2),(0x88,'utf-8',1)):
    for value in ('0','9','28','-73','2147483647','-2147483648','J\u00fcnk',''):
        raw=(value+'\0').encode(encoding)
        u.mem_write(source,raw)
        invoke(r(vt+offset)[0],field,[source,0])
        if value:
            assert r(field+0xf4,2)==((0,storage) if width==2 else (storage,0))
            assert u.mem_read(storage,len(raw))==raw
            assert (r(field+0xc8)[0]&65535)==len(raw)//width-1
        else:assert r(field+0xf4,2)==(0,0)
# The PC _width getter at 0x51bdfd computes the transformed rectangle of
# a shape even when its local horizontal and vertical axes both affect X.
# Exercise that code on synthetic objects without providing an implementation
# of the getter, matrix composition or bounds propagation.
clip,leaf,result=0x4100000,0x4100400,0x4100800
u.mem_map(clip,0x1000)
w(clip+0x18,0x400);w(clip+0xb8,0x11);w(clip+0xc8,leaf)
w(leaf+0x18,0x10000);w(leaf+0xb8,1)
u.mem_write(leaf+0x34,struct.pack('<6f',100,100,0,0,0,0))
u.mem_write(leaf+0xc8,struct.pack('<4f',-31.9,31.35,-9.35,7.65))
for a,b,c,d in [(1,0,0,1),(-1,0,0,1),(.6,.8,-.8,.6),(.5,.3,.75,-.5),(0,1,-1,0)]:
    u.mem_write(clip+0x34,struct.pack('<6f',100*a,100*d,b,c,50,-25))
    assert invoke(0x51bcb0,clip,[0x54,result])&255==1
    assert r(result+4)==(16,)
    width=struct.unpack('<f',u.mem_read(result+12,4))[0]
    assert abs(width-(abs(a)*63.25+abs(c)*17))<0.0001
# Exercise the colour compositor with a non-white parent, signed offsets
# and both extremes of the renderer's clamp.
colour,parent,rgba=0x101d000,0x101d100,0x101d200
for channels,source,expected in (
    ((255,255,255,0,0,0,255,0),(80,120,200,176),(80,120,200,176)),
    ((255,100,25,-16,64,0,255,-255),(255,255,255,255),(239,164,25,0)),
    ((51,255,127,10,200,-2,85,-1),(100,130,255,120),(30,255,125,39))):
    u.mem_write(colour+0x20,struct.pack('<8h',*channels))
    u.mem_write(parent,struct.pack('<4f',*source))
    invoke(0x517760,colour,[rgba,parent])
    actual=struct.unpack('<4f',u.mem_read(rgba,16))
    assert all(abs(x-y)<0.0001 for x,y in zip(actual,expected)),(actual,expected)
print(json.dumps({'status':'PASS','scope':'real x86 instructions on synthetic memory; not live gameplay',
    'checks':['22 writes through both actual virtual setters and stack cleanup','six property cell types','missing property','linear/binary name search','register argument binding','ActionPush(register)','ActionReturn output buffer','custom dispatcher ABI/stack balance','MovieClip::CallMethod full fallback ABI/stack balance','scope/function/operand stacks restored','native text constructor and 16 UTF-8/UTF-16 setter and clear checks','signed colour, opacity, parent modulation and clamping','_width from normal, mirrored, rotated, skewed and quarter-turn transforms']},indent=2))

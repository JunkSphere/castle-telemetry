#!/usr/bin/env python3
"""Read-only input reader conformance against real x86 code with synthetic bindings.
Requires pefile, unicorn and a host shared build of tests/input_fixture.cpp.
The device-rebind helper is stubbed to select an already-bound fixture FlashPad.
No claim about live networking is made by this test.
"""
import argparse,ctypes,hashlib,json,random,re,struct
from pathlib import Path
import pefile
from unicorn import Uc,UC_ARCH_X86,UC_MODE_32,UC_HOOK_CODE
from unicorn.x86_const import *
p=argparse.ArgumentParser();p.add_argument('--exe',required=True);p.add_argument('--text',required=True);p.add_argument('--fixture',required=True);a=p.parse_args()
exe=Path(a.exe).read_bytes();assert hashlib.sha256(exe).hexdigest()=='c3c9e0aa7a59dc390841c80c63f894719a8618d6ac4cd786ea84c148eac2f75e'
pe=pefile.PE(data=exe);image=bytearray(pe.get_memory_mapped_image());b=Path(a.text).read_bytes();image[0x1000:0x1000+len(b)]=b
u=Uc(UC_ARCH_X86,UC_MODE_32);u.mem_map(0x400000,0x490000);u.mem_write(0x400000,bytes(image))
BASE=0x1000000;u.mem_map(BASE,0x40000);u.mem_map(0x2000000,0x20000);u.mem_map(0x3000000,0x1000)
u.reg_write(UC_X86_REG_CR4,0x200);u.reg_write(UC_X86_REG_MXCSR,0x1f80)
SP=0x201f000;STOP=0x3000000
u.mem_write(0x50b710,b'\x8d\x41\x08\xc3') # only fixture device selection
routes=[tuple(map(int,m)) for m in re.findall(r'\{(\d+),(\d+)\}',(Path(__file__).resolve().parents[1]/'src/input_routes.inc').read_text())]
lib=ctypes.CDLL(a.fixture);lib.evaluate.argtypes=[ctypes.c_void_p,ctypes.c_uint,ctypes.c_uint];lib.evaluate.restype=ctypes.c_int
random.seed(124);checks=0
for trial in range(24):
 mem=bytearray(0x40000)
 def w(at,*v):struct.pack_into('<'+'I'*len(v),mem,at-BASE,*v)
 def f(at,value):struct.pack_into('<f',mem,at-BASE,value)
 for port in range(4):
  ctx=BASE+port*0x278;flash=ctx+8;pad=BASE+0x4000+port*0x200;head=BASE+0x6000+port*0x2000
  w(flash+8,pad);w(flash+0x18,trial%3);w(flash+0x2c,trial%3)
  mem[flash+0x1c-BASE]=trial%2;mem[flash+0x30-BASE]=(trial//2)%2
  mem[pad+0x23-BASE]=0x80 if trial%5==0 else 0
  for off in [0x20,0x24,0x34,0x38]:f(flash+off,0.5)
  for off in [0xec,0xf0,0xf4,0xf8]:f(pad+off,random.choice([-1.,-.5,-.25,0.,.25,.5,1.]))
  for off in [0x78,0x90,0xa8,0xc0]:
   mem[flash+off-BASE]=random.randrange(4);mem[flash+off+2-BASE]=random.randrange(4)
  codes=[i+1 for i,r in enumerate(routes) if r==(port,0)]
  w(ctx+0x14,head,len(codes));w(head,head,head+32,head);mem[head+13-BASE]=1
  for i,code in enumerate(codes):
   node=head+32+i*32;binding=head+0x800+i*24
   w(node,head,head,node+32 if i+1<len(codes) else head);w(node+16,code,binding)
   mem[binding+12-BASE]=random.randrange(4);mem[binding+14-BASE]=random.randrange(4)
 u.mem_write(BASE,bytes(mem));buf=(ctypes.c_ubyte*len(mem)).from_buffer(mem)
 for code,route in enumerate(routes,1):
  if route[1]==9:continue
  u.mem_write(SP,struct.pack('<II',STOP,code));u.reg_write(UC_X86_REG_ESP,SP);u.reg_write(UC_X86_REG_ECX,BASE);u.reg_write(UC_X86_REG_EFLAGS,0x202)
  u.emu_start(0x50bc00,STOP,count=10000)
  assert u.reg_read(UC_X86_REG_EIP)==STOP and u.reg_read(UC_X86_REG_ESP)==SP+8
  native=u.reg_read(UC_X86_REG_EAX)&255;read=lib.evaluate(buf,len(mem),code)
  assert read==native,(trial,code,route,read,native)
  checks+=1
 assert lib.evaluate(buf,4,65)==-1 # unreadable memory must not appear as button up
print(json.dumps({'status':'PASS','native_comparisons':checks,'scope':'Real native dispatch/axis/binding code vs C++ reader; synthetic memory; rebind helper stubbed; not live multiplayer'}))

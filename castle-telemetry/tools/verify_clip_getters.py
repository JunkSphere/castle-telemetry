"""Offline regression for the supplied PC executable and a local decoded text dump.
Only the built-in numeric getters run in an emulated process against synthetic clips.
Example: python tools/verify_clip_getters.py castle.exe decrypted_text.bin
"""
from pathlib import Path
import argparse, hashlib, struct
import pefile
from unicorn import Uc, UC_ARCH_X86, UC_MODE_32
from unicorn.x86_const import UC_X86_REG_CR4, UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP, UC_X86_REG_EIP

def run(exe, text):
    raw=exe.read_bytes()
    assert hashlib.sha256(raw).hexdigest()=="c3c9e0aa7a59dc390841c80c63f894719a8618d6ac4cd786ea84c148eac2f75e"
    pe=pefile.PE(data=raw)
    image=bytearray(pe.get_memory_mapped_image())
    code=text.read_bytes()
    image[0x1000:0x1000+len(code)]=code
    base=pe.OPTIONAL_HEADER.ImageBase
    assert base==0x400000
    u=Uc(UC_ARCH_X86, UC_MODE_32)
    u.mem_map(base,(len(image)+4095)&~4095);u.mem_write(base,bytes(image))
    u.reg_write(UC_X86_REG_CR4,u.reg_read(UC_X86_REG_CR4)|0x200)
    obj=0xa00000
    u.mem_map(obj,0x10000)
    sp,stop,out=obj+0xe000,obj+0xf000,obj+0x400
    for table in (0x5ceb24,0x5cf324):
        getter=struct.unpack("<I",u.mem_read(table+0x60,4))[0]
        assert getter==0x51bcb0
        u.mem_write(obj,struct.pack("<I",table))
        def get(key):
            u.mem_write(out,b'\xCC'*16)
            u.mem_write(sp,struct.pack("<III",stop,key,out))
            u.reg_write(UC_X86_REG_ESP,sp);u.reg_write(UC_X86_REG_ECX,obj)
            u.emu_start(getter,stop,count=128)
            assert u.reg_read(UC_X86_REG_EIP)==stop and u.reg_read(UC_X86_REG_ESP)==sp+12
            assert u.reg_read(UC_X86_REG_EAX)&255==1
            result=u.mem_read(out,16)
            tag=struct.unpack_from("<I",result,4)[0]
            assert tag==(4 if key>=0x50 else 16)
            return struct.unpack_from("<I" if tag==4 else "<f",result,12)[0]
        u.mem_write(obj+0xf2,struct.pack("<HH",0,457))
        assert get(0x50)==1 and get(0x51)==457
        u.mem_write(obj+0xf2,struct.pack("<H",351))
        assert get(0x50)==351
        u.mem_write(obj+0x28,struct.pack("<9fBB",-93.,104.,0.,-80.,90.,0.,0.,-50.,26.,1,1))
        assert get(0x4c)==-50 and get(0x4d)==26
        assert get(0x4e)==-93 and get(0x4f)==104
        u.mem_write(obj+0x4c,b"\0\0")
        assert abs(get(0x4e)-80)<.0001 and abs(get(0x4f)-90)<.0001
    print("PASS   MovieClip and Scene   18 native getter probes on synthetic memory")
if __name__=="__main__":
    p=argparse.ArgumentParser()
    p.add_argument('exe',type=Path);p.add_argument('text',type=Path)
    a=p.parse_args()
    run(a.exe,a.text)

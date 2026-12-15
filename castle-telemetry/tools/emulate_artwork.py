"""Smoke-test the compiled x86 companion launch gate, with stubbed Win32 calls.

Run with Python 3, Unicorn 2, pefile and --nm pointing to llvm-nm.
No native process is launched by this test.
"""
import argparse
import json
from pathlib import Path
import struct
import subprocess

import pefile
from unicorn import Uc, UC_ARCH_X86, UC_MODE_32, UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_CR4, UC_X86_REG_EAX, UC_X86_REG_ESP, UC_X86_REG_EIP

args = argparse.ArgumentParser()
args.add_argument("--dll", required=True)
args.add_argument("--nm", default="llvm-nm")
opt = args.parse_args()
pe = pefile.PE(str(Path(opt.dll)))
base = pe.OPTIONAL_HEADER.ImageBase
symbol = next(int(s.split()[0], 16) for s in subprocess.check_output(
    [opt.nm, opt.dll], text=True).splitlines() if s.endswith(" _ct_finish_artwork"))
assert base <= symbol < base + pe.OPTIONAL_HEADER.SizeOfImage
uc = Uc(UC_ARCH_X86, UC_MODE_32)
uc.mem_map(base, (pe.OPTIONAL_HEADER.SizeOfImage + 4095) & ~4095)
uc.mem_write(base, pe.get_memory_mapped_image())
api, stack, final, exe, cmd = 0x600000, 0x60f000, 0x600200, 0x601000, 0x602000
uc.mem_map(api, 0x10000)
uc.reg_write(UC_X86_REG_CR4, 0x200)
targets = {api: "CreateProcessW", api+16: "CloseHandle", api+32: "GetLastError"}
iat = {i.name.decode(): i.address for ent in pe.DIRECTORY_ENTRY_IMPORT
       for i in ent.imports if i.name}
for addr, name in targets.items():
    uc.mem_write(iat[name], struct.pack("<I", addr))
root = r"C:\Program Files (x86)\Steam\steamapps\common\CastleCrashers"
numbers = pe.VS_FIXEDFILEINFO[0]
version = f"{numbers.FileVersionMS >> 16}.{numbers.FileVersionMS & 0xffff}.{numbers.FileVersionLS >> 16}"
helper_name = f"castle-telemetry-art-v{version}.exe"
assert (helper_name+"\0").encode("utf-16le") in Path(opt.dll).read_bytes()
helper = root + "\\plugins\\" + helper_name
command = '"' + helper + '" --finish "' + root + '\\telemetry-logs\\telemetry-test.cctlog"'
for at, s in [(exe, helper), (cmd, command)]:
    uc.mem_write(at, (s + "\0").encode("utf-16le"))

def read(at, n):
    return struct.unpack("<" + "I" * n, uc.mem_read(at, n*4))

def stub(u, pc, _size, _data):
    name = targets[pc]
    sp = u.reg_read(UC_X86_REG_ESP)
    count = {"CreateProcessW":10, "CloseHandle":1, "GetLastError":0}[name]
    ret, *params = read(sp, count + 1)
    result = 1
    if name == "CreateProcessW":
        assert params[:8] == [exe, cmd, 0, 0, 0, 0x08004000, 0, 0], params
        assert read(params[8], 17) == (68,) + (0,)*16
        calls.append("create")
        if succeed:
            u.mem_write(params[9], struct.pack("<4I", 71, 72, 73, 74))
        else:
            result = 0
    elif name == "CloseHandle":
        calls.append(params[0])
    else:
        calls.append("error")
        result = 2
    u.reg_write(UC_X86_REG_EAX, result)
    u.reg_write(UC_X86_REG_ESP, sp + (count+1)*4)
    u.reg_write(UC_X86_REG_EIP, ret)

uc.hook_add(UC_HOOK_CODE, stub, begin=api, end=api+32)
passed = []
for label, normal, complete, ptr, succeed, expected in [
        ("manual", 0, 1, exe, True, []), ("incomplete", 1, 0, exe, True, []),
        ("no helper", 1, 1, 0, True, []), ("empty", 1, 1, exe+2048, True, []),
        ("normal", 1, 1, exe, True, ["create",72,71]),
        ("launch failure", 1, 1, exe, False, ["create","error"])]:
    calls = []
    uc.mem_write(stack, struct.pack("<5I", final, ptr, cmd, normal, complete))
    uc.reg_write(UC_X86_REG_ESP, stack)
    uc.emu_start(symbol, final, count=500)
    assert uc.reg_read(UC_X86_REG_EIP) == final
    assert uc.reg_read(UC_X86_REG_ESP) == stack+4
    assert uc.reg_read(UC_X86_REG_EAX) == (0 if succeed else 2)
    assert calls == expected, (label, calls)
    passed.append(label)
print(json.dumps({"test":"compiled launch gate with mocked Windows APIs", "passed":passed}))


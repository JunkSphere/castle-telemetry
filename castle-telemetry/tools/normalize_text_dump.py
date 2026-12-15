#!/usr/bin/env python3
"""Normalize a read-only runtime .text dump to its PE preferred base for emulation.
Requires pefile. Never writes the executable. Dump from a process without hooks.
"""
import argparse,hashlib
from pathlib import Path
import pefile
p=argparse.ArgumentParser();p.add_argument('--exe',required=True);p.add_argument('--dump',required=True);p.add_argument('--runtime-base',required=True,type=lambda s:int(s,0));p.add_argument('--output',required=True);a=p.parse_args()
exe=Path(a.exe);raw=exe.read_bytes()
if hashlib.sha256(raw).hexdigest()!='c3c9e0aa7a59dc390841c80c63f894719a8618d6ac4cd786ea84c148eac2f75e':raise SystemExit('Unsupported executable')
output=Path(a.output)
if output.resolve() in {exe.resolve(),Path(a.dump).resolve()}:raise SystemExit('Use a new output filename')
pe=pefile.PE(data=raw);section=next(s for s in pe.sections if s.Name.rstrip(b'\0')==b'.text');text=bytearray(Path(a.dump).read_bytes())
if len(text)!=section.Misc_VirtualSize:raise SystemExit(f'Expected a dump of exactly 0x{section.Misc_VirtualSize:x} bytes')
delta=(a.runtime_base-pe.OPTIONAL_HEADER.ImageBase)&0xffffffff;n=0
for block in pe.DIRECTORY_ENTRY_BASERELOC:
    for item in block.entries:
        off=item.rva-section.VirtualAddress
        if item.type==3 and 0<=off<=len(text)-4:
            value=int.from_bytes(text[off:off+4],'little');text[off:off+4]=((value-delta)&0xffffffff).to_bytes(4,'little');n+=1
with output.open('xb') as f:f.write(text)
print(f'Wrote {len(text)} bytes; normalized {n} HIGHLOW relocation entries. Original files untouched.')

#!/usr/bin/env python3
"""Exercise the compiled startup profile check and normal-exit path in Unicorn.

Win32 waits, the worker body and MinHook installation use controlled stubs.
The actual cdecl detour/trampoline/game exit instructions execute at two bases.
This checks ordering and ABI, not real Windows scheduling, disk I/O or gameplay.
"""
import argparse
import hashlib
import json
import struct
import subprocess
from pathlib import Path

import pefile
from unicorn import Uc, UC_ARCH_X86, UC_MODE_32, UC_HOOK_CODE
from unicorn.x86_const import *

p = argparse.ArgumentParser()
p.add_argument('--exe', required=True)
p.add_argument('--text', required=True)
p.add_argument('--dll', required=True)
p.add_argument('--nm', required=True)
a = p.parse_args()
exe = Path(a.exe).read_bytes()
assert hashlib.sha256(exe).hexdigest() == 'c3c9e0aa7a59dc390841c80c63f894719a8618d6ac4cd786ea84c148eac2f75e'
symbols = {parts[2]: int(parts[0], 16) for line in subprocess.check_output([a.nm, a.dll], text=True).splitlines()
           if len(parts := line.split()) == 3 and all(c in '0123456789abcdefABCDEF' for c in parts[0])}
profile = json.loads((Path(__file__).resolve().parents[1] / 'docs/profile.json').read_text())
DLL, DATA, API, STACK, STOP = 0x20000000, 0x03000000, 0x03100000, 0x04000000, 0x05000000
SP, EVENT = STACK + 0x1f000, 0x779


class Machine:
    def __init__(self, base):
        self.base = base
        self.u = Uc(UC_ARCH_X86, UC_MODE_32)
        for address, size in [(0, 0x10000), (DATA, 0x10000), (API, 0x10000), (STACK, 0x20000), (STOP, 0x1000)]:
            self.u.mem_map(address, size)
        self.u.reg_write(UC_X86_REG_CR4, self.u.reg_read(UC_X86_REG_CR4) | 0x200)
        game = pefile.PE(data=exe)
        image = bytearray(game.get_memory_mapped_image())
        text = Path(a.text).read_bytes()
        image[0x1000:0x1000+len(text)] = text
        for block in game.DIRECTORY_ENTRY_BASERELOC:
            for e in block.entries:
                if e.type == 3:
                    struct.pack_into('<I', image, e.rva, (struct.unpack_from('<I', image, e.rva)[0] + base - game.OPTIONAL_HEADER.ImageBase) & 0xffffffff)
        self.u.mem_map(base, (len(image)+4095) & ~4095)
        self.u.mem_write(base, bytes(image))
        for block in profile['blocks']:
            actual = image[block['rva']:block['rva']+block['size']]
            assert all((x & m) == (y & m) for x, y, m in zip(actual, bytes.fromhex(block['bytes']), bytes.fromhex(block['mask']))), block['name']
        dll = pefile.PE(a.dll)
        self.preferred = dll.OPTIONAL_HEADER.ImageBase
        dll.relocate_image(DLL)
        self.u.mem_map(DLL, (dll.OPTIONAL_HEADER.SizeOfImage+4095) & ~4095)
        self.u.mem_write(DLL, bytes(dll.get_memory_mapped_image()))
        self.imports = {}
        for library in dll.DIRECTORY_ENTRY_IMPORT:
            for item in library.imports:
                address = API + len(self.imports)*16
                self.imports[address] = item.name.decode() if item.name else str(item.ordinal)
                self.w(item.address, address)
        for rva, name in [(0x1a6098, 'ExitProcess'), (0x1a6144, 'GetCurrentProcess'), (0x1a61dc, 'TerminateProcess')]:
            address = API + len(self.imports)*16
            self.imports[address] = name
            self.w(base+rva, address)
        self.exports = {s.name.decode(): DLL+s.address for s in dll.DIRECTORY_ENTRY_EXPORT.symbols if s.name}
        self.tid = 77
        self.last_error = 0x12345678
        self.wait_result = 0
        self.worker_result = 0
        self.event_result = EVENT
        self.create_status = self.enable_status = 0
        self.packaged = 0
        self.trace = []
        self.terminal = None
        self.return_original = False
        self.w(0x30, DATA+0x9000)  # synthetic PEB, NtGlobalFlag clear
        self.u.hook_add(UC_HOOK_CODE, self.callback)

    def sym(self, name):
        return DLL + symbols[name] - self.preferred

    def w(self, address, *values):
        self.u.mem_write(address, struct.pack('<'+'I'*len(values), *values))

    def r(self, address, count=1):
        return struct.unpack('<'+'I'*count, self.u.mem_read(address, count*4))

    def flag(self, name):
        return self.u.mem_read(self.sym(name), 1)[0]

    def capture(self, enabled):
        self.u.mem_write(self.sym('__ZN2ct7enabledE'), bytes([enabled]))

    def string(self, address):
        out = bytearray()
        for i in range(1024):
            c = self.u.mem_read(address+i, 1)[0]
            if not c:
                return out.decode('ascii')
            out.append(c)
        raise AssertionError('Unterminated string')

    def callback(self, u, ip, size, user):
        sp = u.reg_read(UC_X86_REG_ESP)
        args = lambda n: self.r(sp+4, n)
        count, result = 0, 0
        name = self.imports.get(ip)
        if ip == self.sym('__ZN2ct6workerEPv@4'):
            assert self.r(self.sym('__ZN2ctL16worker_thread_idE.0')) == (self.tid,)
            assert args(1) == (DATA+0x800,)
            self.trace.append('worker_return')
            count, result = 1, self.worker_result
        elif ip == self.sym('__ZN2ct18startup_checkpointEPKcj'):
            self.trace.append(self.string(args(2)[0]))
        elif ip == self.sym('_MH_CreateHook@12'):
            target, hook, original = args(3)
            assert target == self.base+0x17916c
            assert hook == self.sym('__ZN2ctL17hook_process_exitEj')
            assert self.u.mem_read(target, 5) == b'\x8b\xff\x55\x8b\xec'
            self.trace.append('prepare_exit_hook')
            if self.create_status == 0:
                trampoline = DATA+0x1000
                self.u.mem_write(trampoline, bytes(self.u.mem_read(target, 5)) + b'\xe9' + struct.pack('<i', target+5-(trampoline+10)))
                self.w(original, trampoline)
            count, result = 3, self.create_status
        elif ip == self.sym('_MH_EnableHook@4'):
            target = args(1)[0]
            assert target == self.base+0x17916c
            assert self.flag('__ZN2ct7enabledE') == 1  # activation precedes arming
            self.trace.append('arm_exit_hook')
            if self.enable_status == 0:
                self.u.mem_write(target, b'\xe9' + struct.pack('<i', self.sym('__ZN2ctL17hook_process_exitEj')-target-5))
            count, result = 1, self.enable_status
        elif ip == self.sym('_MH_StatusToString@4'):
            self.u.mem_write(DATA+0x900, b'test_error\0')
            count, result = 1, DATA+0x900
        elif ip == self.sym('_snprintf'):
            dest, capacity, fmt = args(3)
            text = self.string(fmt).encode()[:capacity-1]
            self.u.mem_write(dest, text+b'\0')
            result = len(text)
        elif ip == DATA+0x1000:
            assert not self.flag('__ZN2ct7enabledE')
            assert self.flag('__ZN2ct14stop_requestedE')
            assert self.flag('__ZN2ct16normal_exit_seenE')
            assert self.r(self.sym('__ZN2ct16normal_exit_codeE')) == args(1)
            assert self.last_error == 0x12345678
            self.trace.append(('original_exit', args(1)[0]))
            if not self.return_original:
                return  # execute the real trampoline and game's exit tail
        elif ip == self.base+0x17f1b1:
            result = self.packaged  # stub package-detection helper, no CRT model
        elif ip == self.base+0x1791f1:
            self.trace.append('managed_exit_probe')
        elif name in ('memcpy', 'memmove'):
            dest, src, length = args(3)
            u.mem_write(dest, bytes(u.mem_read(src, length)))
            result = dest  # cdecl: the caller removes these arguments.
        elif name == 'memset':
            dest, value, length = args(3)
            u.mem_write(dest, bytes([value & 255]) * length)
            result = dest
        elif name == 'CreateEventW':
            assert args(4) == (0, 1, 0, 0)
            self.trace.append('create_event')
            count, result = 4, self.event_result
        elif name == 'CloseHandle':
            assert args(1) == (EVENT,)
            self.trace.append('close_event')
            count, result = 1, 1
        elif name == 'GetCurrentThreadId':
            result = self.tid
        elif name == 'GetLastError':
            result = self.last_error
        elif name == 'SetLastError':
            self.last_error = args(1)[0]
            count = 1
        elif name == 'SetEvent':
            assert args(1) == (EVENT,)
            assert self.trace[-1] == 'worker_return'
            self.trace.append('worker_done')
            count, result = 1, 1
        elif name == 'WaitForSingleObject':
            assert args(2) == (EVENT, 3000)
            assert not self.flag('__ZN2ct7enabledE') and self.flag('__ZN2ct14stop_requestedE')
            assert self.flag('__ZN2ct16normal_exit_seenE')
            self.trace.append(('wait', self.wait_result))
            self.last_error = 0x88776655
            count, result = 2, self.wait_result
        elif name == 'GetCurrentProcess':
            result = 0xffffffff
        elif name in ('ExitProcess', 'TerminateProcess'):
            if name == 'ExitProcess':
                code = args(1)[0]
            else:
                process, code = args(2)
                assert process == 0xffffffff
            self.terminal = (name, code)
            u.emu_stop()
            return
        else:
            if name is not None:
                raise AssertionError('Unexpected API: '+name)
            return
        ret = self.r(sp)[0]
        u.reg_write(UC_X86_REG_EAX, result)
        u.reg_write(UC_X86_REG_ESP, sp+4+4*count)
        u.reg_write(UC_X86_REG_EIP, ret)

    def invoke(self, address, args=(), cleanup=0, terminal=False):
        self.w(SP, STOP, *args)
        self.u.reg_write(UC_X86_REG_ESP, SP)
        self.u.reg_write(UC_X86_REG_EFLAGS, 0x202)
        saved = {UC_X86_REG_EBX: 0x13131313, UC_X86_REG_ESI: 0x24242424,
                 UC_X86_REG_EDI: 0x35353535, UC_X86_REG_EBP: 0x46464646}
        for register, value in saved.items():
            self.u.reg_write(register, value)
        self.u.emu_start(address, STOP, count=100000)
        if terminal:
            assert self.terminal is not None
        else:
            assert self.u.reg_read(UC_X86_REG_EIP) == STOP
            assert self.u.reg_read(UC_X86_REG_ESP) == SP+4+4*cleanup
            for register, value in saved.items():
                assert self.u.reg_read(register) == value, register
        return self.u.reg_read(UC_X86_REG_EAX)

    def prepare(self):
        return self.invoke(self.sym('__ZN2ct25prepare_worker_completionEv')) & 255

    def create(self):
        return self.invoke(self.sym('__ZN2ct20shutdown_create_hookEjPcj'), [self.base, DATA+0x500, 256]) & 255

    def arm(self):
        self.capture(True)
        return self.invoke(self.sym('__ZN2ct12shutdown_armEPcj'), [DATA+0x500, 256]) & 255

    def set_worker_id(self):
        self.w(self.sym('__ZN2ctL16worker_thread_idE.0'), 77)


def check_startup_profile(machine):
    """Run the production check called by the worker on the mapped game image."""
    check = machine.sym('__ZN2ct24runtime_profile_mismatchEj')
    def mismatch():
        result = machine.invoke(check, [machine.base])
        return machine.string(result) if result else None

    assert mismatch() is None, 'A supported executable must reach the next startup step'
    results = ['matching_image']
    for block in profile['blocks']:
        if block['size'] <= 256:
            continue
        # Exercise every later chunk and the short final chunk. Use a verified
        # byte, as relocation fields are deliberately excluded by the profile.
        mask = bytes.fromhex(block['mask'])
        offsets = {max(i for i in range(start, min(start + 256, len(mask))) if mask[i])
                   for start in range(256, len(mask), 256)}
        for offset in sorted(offsets):
            addr = machine.base + block['rva'] + offset
            saved = bytes(machine.u.mem_read(addr, 1))
            machine.u.mem_write(addr, bytes([saved[0] ^ (mask[offset] & -mask[offset])]))
            assert mismatch() == block['name'], (block['name'], offset)
            machine.u.mem_write(addr, saved)
            results.append(f'{block["name"]}_mismatch_{offset}')
    assert mismatch() is None, 'The intact image must still pass after a failed attempt'
    return results


checks = []
startup_checks = {}
for base in (0x400000, 0x50000000):
    # Event creation/failure cleanup and all worker-return values.
    m = Machine(base)
    startup_checks[hex(base)] = check_startup_profile(m)
    m.event_result = 0
    assert not m.prepare() and not m.create()
    assert 'prepare_exit_hook' not in m.trace
    checks.append((hex(base), 'event_failure_refuses_hook'))
    m = Machine(base)
    assert m.prepare()
    m.invoke(m.sym('__ZN2ct19cancel_worker_startEv'))
    assert m.r(m.sym('__ZN2ctL11worker_doneE')) == (0,)
    assert m.trace == ['create_event', 'close_event']
    checks.append((hex(base), 'failed_thread_start_closes_event'))
    for result in (0, 5, 10):
        m = Machine(base)
        assert m.prepare()
        m.worker_result = result
        assert m.invoke(m.sym('__ZN2ct12worker_entryEPv@4'), [DATA+0x800], 1) == result
        assert m.trace[-2:] == ['worker_return', 'worker_done']
        checks.append((hex(base), 'worker_completion_'+str(result)))
    for phase in ('create', 'enable'):
        m = Machine(base)
        assert m.prepare()
        if phase == 'create':
            m.create_status = 8
            assert not m.create()
        else:
            assert m.create()
            m.enable_status = 8
            assert not m.arm()
        assert m.u.mem_read(base+0x17916c, 5) == b'\x8b\xff\x55\x8b\xec'
        checks.append((hex(base), phase+'_failure_leaves_exit_original'))
    for mode, wait, tid, packaged, code in [
        ('normal', 0, 88, 0, 0), ('nonzero_exit', 0, 88, 0, 123),
        ('timeout', 258, 88, 0, 0xffffffff), ('wait_failed', 0xffffffff, 88, 0, 9),
        ('worker_self_exit', 0, 77, 0, 17), ('crt_alternate_tail', 0, 88, 1, 7),
        ('already_stopped', 0, 88, 0, 3), ('cdecl_return_probe', 0, 88, 0, 21),
    ]:
        m = Machine(base)
        assert m.prepare() and m.create() and m.arm()
        m.set_worker_id()
        m.tid, m.wait_result, m.packaged = tid, wait, packaged
        if mode == 'already_stopped':
            m.capture(False)
            m.u.mem_write(m.sym('__ZN2ct14stop_requestedE'), b'\1')
        m.return_original = mode == 'cdecl_return_probe'
        m.invoke(base+0x17916c, [code], terminal=not m.return_original)
        assert m.trace.count(('original_exit', code)) == 1
        waits = [s for s in m.trace if isinstance(s, tuple) and s[0] == 'wait']
        assert waits == ([] if tid == 77 else [('wait', wait)])
        if not m.return_original:
            assert m.terminal == ('TerminateProcess' if packaged else 'ExitProcess', code)
        checks.append((hex(base), mode))
    # Loader teardown must remain nonblocking and must not signal completion.
    m = Machine(base)
    assert m.prepare()
    m.capture(True)
    m.invoke(m.exports['plugin_deinit'], [0], 1)
    assert m.trace == ['create_event']
    assert not m.flag('__ZN2ct7enabledE') and m.flag('__ZN2ct14stop_requestedE')
    checks.append((hex(base), 'deinit_no_wait_or_false_completion'))

print(json.dumps({'scope': __doc__.strip(), 'dll_sha256': hashlib.sha256(Path(a.dll).read_bytes()).hexdigest(),
                  'guard_regions': len(profile['blocks']), 'guard_bytes': sum(b['size'] for b in profile['blocks']),
                  'startup_checks': startup_checks, 'checks': checks, 'status': 'PASS'}, indent=2))

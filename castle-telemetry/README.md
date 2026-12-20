# Castle Telemetry recorder

32-bit Windows plugin for local recording of Castle Crashers gameplay.

[Features and installation](../START_HERE.md) · [Build instructions](../BUILDING.md) · [Configuration](castle-telemetry.ini)

## Supported executable

The DLL requires this exact file hash, regardless of the executable's filename:

```text
SHA256 c3c9e0aa7a59dc390841c80c63f894719a8618d6ac4cd786ea84c148eac2f75e
PE32 i386; preferred base 0x00400000; SizeOfImage 0x0048d000
PE timestamp 0x6a4d42bf
```

The PE timestamp is a header value, not independent proof of a release date. Other builds fail closed and produce a diagnostic log. The logger waits up to 120 seconds for the executable's packed code to become available, then checks 28 code/data regions before installing hooks. ASLR is supported using RVAs and masks for relocated immediates. There is no "force unknown build" option.

MAIN's hash is **not** an activation requirement: modified PAKs are allowed. The default property/function names must still exist in the scripts being used.

## Capture

Choose **Log** (the default), **Demo** or **Reduced Demo** in Setup or Studio’s **File → Recording settings (INI)**. Log records detailed actor data, RNG draws and ordered changes within each tick. Both Demo presets skip RNG draws and ordered property changes. Demo preserves individual event timestamps. Reduced Demo also omits some timestamps for drawing updates, calls, camera samples and player names, while retaining tick timing.

The `demo=1` switch selects the Demo format. Use the Studio presets to apply the corresponding capture rules. The recorder honours `compact_timing=1` only with `demo=1` and `paranoid=0`. See [Reduced Demo timing](docs/COMPACT_FORMAT.md#reduced-demo-timing) for the exact event list and header fields.

Each `tick_end` includes `scene` (the loaded/requested asset basename), `scene_status` (`loading`, `loaded` or `unknown`) and `scene_id`. `scene_state` retains the full script path and transition evidence. During loading the name is the destination, not proof that the destination is already active. The name comes from the observed SWF path. It is not an independently inspected PAK filename. No INI change is needed.

When enabled, the binary RNG stream records every profiled raw draw rather than spending the selected AS-call budget on RNG. Complete 624-word checkpoints and deterministic reconstruction support state queries between checkpoints. Calls outside an observed tick remain unscoped. Bounded queues, batched writes and binary encoding limit work, but no zero-overhead claim is made. See [RNG.md](docs/RNG.md) for optional `rng_enabled=0` timing comparisons and reader commands. Both streams are now compressed by the worker. See [format details](docs/COMPACT_FORMAT.md).

## Build

Keep `castle-telemetry-studio` alongside this source folder. The build uses its Cargo package version and Windows resource template. Only the versioned plugin goes in the game’s existing `plugins` folder alongside the versioned helper. Move older telemetry versions out before installing it.

The supplied build used [LLVM-MinGW](https://github.com/mstorsjo/llvm-mingw) release `20261202`, UCRT, Clang 23.1.7, target `i686-w64-mingw32`. MinHook 1.3.4 and Zstandard 1.5.7 are vendored. No game SDK, decompiler, decrypted assets or unpacker is needed to build the DLL.

Linux:

```bash
LLVM_MINGW=/absolute/path/to/llvm-mingw ./build.sh
```

Windows PowerShell, using the Windows LLVM-MinGW distribution:

```powershell
.\build.ps1 -LlvmMingw C:\Tools\llvm-mingw
```

Windows PowerShell build and Windows smoke execution have not been run here. The Linux cross-build has. Do not switch the target to x86_64: the observed process, object pointers and hooks are 32-bit. Plain MinGW GCC is not a drop-in substitute because `safe_read.c` uses Microsoft's SEH syntax; LLVM-MinGW enables it with `-fms-extensions`.

Offline tests:

```bash
g++ -std=c++17 -O2 -pthread tests/core_test.cpp -o build/core_test
./build/core_test
g++ -std=c++17 -O2 tests/scene_test.cpp -o build/scene_test
./build/scene_test
g++ -std=c++17 -O2 -pthread tests/rng_core_test.cpp -o build/rng_core_test
./build/rng_core_test
python3 -m unittest discover -s tests -p 'test_*.py'
```

The optional `tools/emulate_native.py` additionally needs `pefile`, `unicorn`, the exact supplied EXE and its unpacked `.text` bytes at the preferred base. Those copyrighted game bytes are not included. See the research report for the evidence and reproduction scope.

`tools/emulate_rng_hooks.py` executes the compiled RNG hooks and supplied native routines together, including scoped calls. Its synthetic Windows/TLS/I/O setup is documented in [RNG.md](docs/RNG.md). It is not a live game test.

`tools/emulate_loader.py` exercises the supplied cc-plugins loader against the compiled DLL with stubbed OS APIs. Use the exact loader at `../build-dependencies/cc-plugins/dinput8.dll`. Reproduction instructions are in [LOADER_FIX.md](docs/LOADER_FIX.md).

`tools/emulate_shutdown.py` executes the compiled shutdown hook and the supplied game's exit tail at two bases. It checks completion signalling, bounded waits, failure paths, exit-code forwarding and cdecl stack/register preservation. Its worker, waits and hook installation are stubbed. See [NORMAL_EXIT.md](docs/NORMAL_EXIT.md) for scope and local acceptance steps.

## Configuration

Edit `properties` (up to 16 direct dynamic properties), `trace_functions` (up to 16 dispatch names) and `world_path` in the INI, then restart. For example, add an enemy state or attack timer to `properties`. Dotted property expressions and recursive arrays are not implemented. Built-in rendering properties such as `_x` require native getter-specific decoding; use the confirmed logical `x` and `y` fields.

`trace_all=1` observes names that pass through MovieClip/Scene `CallMethod`, within the call budget. It is a short diagnostic mode and can generate large logs. Other native classes' call methods, raw property assignments, inline opcode execution and arbitrary local registers are not automatically traced by this hook. The documented dispatcher/opcode/register interfaces provide the next extension points without script edits.

This is local observation infrastructure only. The DLL contains no detection rules, network transport or tamper protection. The separate Studio application supplies the first position/timeline viewer. Logs must not be treated as trustworthy anti-cheat attestations yet.

# Supplied plugin loader: startup failure and fix

Build identifier: `loader-fix-1`, 2026-12-05.

The previous telemetry DLL was incompatible with the user's cc-plugins loader. It started a background thread in `DllMain`, but lacked the loader's required `plugin_init` export. The loader then called `FreeLibrary`, which could unmap the DLL while that thread was starting or running. The worker's later attempt to pin its module did not protect this interval.

The user confirmed that removing only the telemetry DLL restored normal launch. The supplied old-build JSONL contained just a session header, so the DLL had loaded and written a file. It did not establish successful hashing, hook installation, or gameplay capture. The loader's unload sequence is confirmed below; without a crash dump, the exact faulting instruction in the user's run remains unverified.

## Evidence from the supplied loader

Analyzed file: `dinput8(1).dll`, 7,168 bytes, PE32/i386, preferred image base `0x10000000`.

```text
SHA256 d3e40bab0073e0aa6714d3b462293ec4c411c19d4d80a4b6aff172a0f75484ab
```

All addresses below are RVAs in this loader, not game addresses or guessed telemetry offsets. Add its actual load base to inspect them in a debugger.

| Loader RVA | Observed instructions/behavior |
| --- | --- |
| `0x1360` | Enumeration routine takes game directory and executable module as cdecl arguments; searches `plugins\*.dll` |
| `0x1603` | Calls `LoadLibraryA` for a plugin |
| `0x1614` | Calls `GetProcAddress` for `plugin_init`; `test eax,eax` then branch at `0x161b` to `0x1686` when absent |
| `0x1625` | Looks up optional `plugin_deinit` |
| `0x162c`–`0x1635` | Fills the plugin field of a stack context, pushes its address, then `call ebx` to initialize; no caller argument cleanup |
| `0x163d` / `0x1644` | Stores the module and deinit pointer in registry arrays at `0x3210` / `0x3214` |
| `0x1686`–`0x169e` | Logs missing export, pushes the plugin handle, then calls `FreeLibrary` |
| `0x1736`–`0x1751` | Constructs shutdown context `{0,0,plugin}`, pushes its address, calls deinit; no caller argument cleanup |
| `0x1707` | Calls `FreeLibrary` after deinitialization |

The loader logs init's integer result and retains the module regardless of that value. A missing init export, however, takes the unload branch. Enumeration is limited to 16 registered plugins in this binary.

## Confirmed x86 calling contract

```cpp
struct PluginContext {
    HMODULE executable;    // offset 0
    const char* game_dir;  // offset 4; loader-owned
    HMODULE plugin;        // offset 8
};                         // size 12

extern "C" int  WINAPI plugin_init(const PluginContext*);
extern "C" void WINAPI plugin_deinit(const PluginContext*);
```

Both entrypoints use stdcall: one pointer argument, callee removes four argument bytes (`ret 4`). The undecorated names must be in the PE export table. The shutdown context has null executable/directory fields and the plugin module at offset 8. The telemetry implementation accepts an opaque pointer and retains no loader-owned stack memory.

## Changes in the fixed build

- `DllMain` records its module handle and returns. It does not start a worker.
- `plugin_init` starts telemetry through a single-instance gate. It pins the module with `GetModuleHandleExW(FROM_ADDRESS | PIN)` **before** creating its worker. Pin failure creates no worker. Thread creation failure returns a negative init result and writes a debugger message.
- `plugin_deinit` disables observation and requests shutdown without waiting or unloading code. The module remains pinned until process exit; hot unload is not supported.
- The standalone DirectInput proxy starts the same worker after a successful forwarded `DirectInput8Create`. Loading the DLL alone no longer starts telemetry.
- Session records include `build:"loader-fix-1"`, `entry_mode`, and `diagnostic_only`. Startup checkpoints are flushed before each risky initialization phase. Normal gameplay records remain buffered on the writer thread.
- `diagnostic_only=1` runs executable/hash/runtime-profile checks without allocating the event queue or installing game hooks. This is optional; normal capture remains the default, including when no INI exists.

The native object layout, hook targets and entity/function capture logic are unchanged by this startup fix. Hooks initially forward without observation; the worker enables capture after flushing installation status. Logs remain in `telemetry-logs` beside the host EXE.

## Tests and their limits

`tools/emulate_loader.py` maps the actual supplied loader and compiled telemetry DLL into Unicorn. It executes their native x86 enumeration, DllMain, initialization, duplicate initialization and shutdown instructions. Win32 calls use controlled stubs; `CreateThread` records the request but does not execute the worker.

The fixed build passed:

1. DllMain creates no worker.
2. The actual loader finds the required exports and retains the plugin.
3. Init sees the expected 12-byte context and leaves the loader stack balanced.
4. Module pinning precedes the one worker creation request; duplicate init creates no second worker.
5. Shutdown receives the observed context, leaves the stack balanced, and returns through the loader's registry cleanup.

Against the previous binary, the same harness reproduced DllMain requesting a worker, missing `plugin_init`, and the loader calling `FreeLibrary` without registration. This establishes the unsafe sequence, not a timed live crash reproduction. The PE artifact check also confirms both undecorated exports, x86 architecture and expected dependencies. The optional Windows smoke executable was rebuilt with `--plugin` support but has not been run here.

Reproduce the instruction test on Linux with the exact supplied loader and LLVM-MinGW:

```bash
python3 -m pip install pefile unicorn
python3 tools/emulate_loader.py \
  --loader /path/to/your/dinput8.dll \
  --dll bin/dinput8.dll \
  --nm /path/to/llvm-mingw/bin/llvm-nm
```

Optionally add `--old-dll /path/to/previous/castle-telemetry.dll` to exercise the old unsafe startup. Starting with 0.8.1, the supplied loader is included under `cc-plugins` in the Windows ZIP. The old recorder binary is excluded. The test invokes the user-defined DllMain directly, not Windows' complete PE/CRT/TLS initialization. Neither it nor the build checks run Castle Crashers, exercise real Windows loader scheduling, install MinHook in the game, or demonstrate valid gameplay telemetry. Those remain local acceptance tests in TESTING.md.

## Install this correction

Close the game and replace only `plugins\castle-telemetry.dll`. Keep the existing root `dinput8.dll`, ping-fix plugin and any existing telemetry INI. No additional file is needed for default capture. Launch normally and inspect the newest file in `CastleCrashers\telemetry-logs`. If it still exits, preserve that file and `cc-plugins.log`; the last flushed checkpoint will narrow the next investigation.

# Automatic completion on normal game exit

Build `auto-stop-1` replaces manual STOP-file handling with a hook at the supported executable's native CRT process-exit tail. Replace only `plugins\castle-telemetry.dll`, launch, play, and quit normally. Logs remain under `CastleCrashers\telemetry-logs`. No helper process, additional download or INI change is required. Existing STOP files are ignored.

## Static evidence

The supplied EXE has SHA-256 `c3c9e0aa7a59dc390841c80c63f894719a8618d6ac4cd786ea84c148eac2f75e`. Addresses below are RVAs; add the loaded EXE base. The preferred base is `0x00400000`. Evidence comes from its decoded native `.text`, import table and relocations, not an assumed Flash runtime or guessed Windows function signature.

| RVA | Observed instructions and interpretation |
| --- | --- |
| `0x166347`–`0x166358` | Calls the game entry function at `0x10e240`, preserves its EAX return in ESI, then pushes ESI into `0x1792d6` on the native/non-managed branch. |
| `0x1792d6`–`0x1792eb` | One-argument cdecl wrapper: pushes two zero flags and its exit code, calls `0x179053`, then caller cleanup `add esp,0xc`. |
| `0x179131`–`0x17913d` | Calls the cleanup/unlock helper at `0x17915d`, then for process termination pushes the original code and calls `0x17916c`. |
| `0x17916c`–`0x1791ac` | Process-exit tail; prologue `8b ff 55 8b ec`. Tests a runtime predicate, optionally calls imported `TerminateProcess`, probes managed exit, then calls imported `ExitProcess` with its original argument. |
| `0x1a6098` | Import address table entry for `KERNEL32.dll!ExitProcess`; called at `0x1791a6`. |
| `0x1a61dc` | Import address table entry for `KERNEL32.dll!TerminateProcess`; called by the alternate tail branch at `0x179194`. |

The hook target is `base+0x17916c`, inferred as `void __cdecl(uint32_t exit_code)` from the caller and callee stack use. Its entire 65-byte tail is an added profile guard with masks derived from PE HIGHLOW relocations. All 22 profile regions (1,596 bytes) must match before activation, as must the exact on-disk EXE hash. MinHook relocates the five-byte prologue into the original trampoline. No OS API implementation or executable file is patched.

## Shutdown ordering

1. Plugin initialization creates a manual-reset completion event before creating the worker. The module remains pinned. The worker wrapper records its thread ID and signals completion only after `worker()` returns, including early setup failures.
2. The exit detour is prepared alongside the existing hooks. It is enabled separately after the worker's final capture-enable store. Thus startup cannot re-enable capture after the exit hook requests a stop. The `exit_hook_enable_ok` startup checkpoint confirms arming; the additional startup transaction does not run each tick.
3. The exit hook records the exit code, disables new observations and requests worker stop. It waits on the completion event for at most 3,000 ms, unless it is itself running on the worker thread. It does not join under DLL detach, read game objects or write files. It is excluded from `active_hooks`, so it cannot hold up its own callback drain.
4. The existing worker drains the queues, permits active callbacks up to two seconds to finish, writes RNG End and final JSON stats, flushes and closes both files. Only then does its wrapper signal completion. The event remains valid until process termination, even if capture stopped earlier.
5. The hook restores LastError and forwards the original exit code to the original native tail, regardless of wait success, timeout or failure. The original code chooses the OS exit path. `plugin_deinit` and `DllMain` remain nonblocking; neither performs final file writes.

Windows [ExitProcess documentation](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-exitprocess) specifies that other threads are terminated before DLL_PROCESS_DETACH. Waiting for the writer in DLL detach would therefore be too late. The hook runs before that OS transition. [WaitForSingleObject](https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-waitforsingleobject) supplies the finite exit wait.

Once capture is running, this adds no per-tick/per-draw work. STOP filesystem polling was removed. The game can spend up to three additional seconds finishing at exit; successful completion returns from the wait as soon as the writer signals. Performance in a live Windows process has not been measured for this build.

## Verification and remaining live test

The Linux LLVM-MinGW cross-build, 19 Python reader/validator tests, three native core test programs, supplied-loader entrypoint emulation, and compiled RNG-hook regressions pass. `tools/emulate_shutdown.py` passes 32 scenarios across EXE bases `0x00400000` and `0x50000000`. It executes the compiled shutdown code, cdecl trampoline and actual game exit tail. Covered cases include event/thread setup failures, worker success/early-return completion, detour setup failures, normal and nonzero exits, wait timeout/failure, self-wait avoidance, an already stopped writer, both native tail branches, nonvolatile registers/stack cleanup, and nonblocking plugin deinitialization.

The emulator stubs Windows APIs, the worker body, MinHook installation and two CRT environment helpers. It checks the requested wait duration/order; it does not simulate actual wall-clock waiting, disk flushes or concurrent Windows scheduling. RNG regressions separately execute the actual RNG writer's finish path with stubbed I/O. The existing live capture validates the previous manual completion, not this new automatic exit hook. No full Windows/game execution was available here.

To reproduce the new instruction checks, install Python `pefile` and `unicorn`, build the DLL, and use the normalized native text dump described in TESTING.md:

```bash
python tools/emulate_shutdown.py --exe /path/castle.exe --text /path/cc-text-preferred.bin --dll bin/dinput8.dll --nm /path/llvm-mingw/bin/llvm-nm
```

For the local acceptance test:

1. Close the game and replace only its telemetry plugin. Keep the root `dinput8.dll` loader and the ping-fix DLL.
2. Start through Steam, enter a level, move and deal/take damage for roughly a minute. The session should say `build:"auto-stop-1"`; startup should contain `exit_hook_enable_ok`.
3. Quit through the game's normal quit action. Let the process finish; do not create a STOP file. Repeat in a separate launch with normal window close/Alt+F4 if supported by the game.
4. After exit, the JSONL tail should be `event:"stopped"`, `stop_reason:"normal_process_exit"`, `process_exit_code:0` for an ordinary successful exit. Inspect counters too; completion does not erase earlier drops/errors. The matching RNG file should pass `python tools/rng_log.py FILE.rng --require-complete`.
5. Keep/send the matching files. They provide the needed live verification of the exit path and successful writer completion.

Closing before the hook arms, a different termination path, an active callback that cannot return, a disk error or the bounded wait expiring can leave incomplete logs. Crashes and forced termination are outside this change; partial/corrupt tails are acceptable for this milestone. There is no crash handler, external recorder or crash recovery protocol. The optional `CastleTelemetry_Stop` export remains available for developer diagnostics; normal users need no stop command.

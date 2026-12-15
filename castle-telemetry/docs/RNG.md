# Native RNG observation — auto-stop-1 (rng-state-2 model)

> In compact-1 these existing logical streams are stored together inside `.cctlog`. Export them with Castle Telemetry Studio to use the commands below. See [COMPACT_FORMAT.md](COMPACT_FORMAT.md) for the physical container and camera additions.

This build adds observation of the game's MT state, every call through its profiled MT generator, reseeds, and the ActionScript `random(n)` opcode. It keeps the existing player/enemy/damage telemetry. The RNG stream is a binary `.rng` companion to each JSONL capture; both use the same clock, context IDs and observed tick numbers. Only the replacement DLL is needed in the game's existing `plugins` folder.

**Verification:** the first live RNG capture validates all 7,731 raw outputs, 7,816 `random(n)` arguments/results, 205 subsequent full-state comparisons, and clean STOP completion. The current build distinguishes the verified constructor's not-yet-published descriptor from an unexpected missing descriptor. This correction passes actual compiled-hook/constructor instruction tests at two load addresses, including a negative case that must remain incomplete; it still needs live confirmation. See [RNG_LIVE_CAPTURE.md](RNG_LIVE_CAPTURE.md) for counts, timing limits and the retained warning in the older capture.

## Evidence and native contract

The user-supplied `castle_tas.zip` identified useful candidate functions and globals. Its `cctas/rng.py`, `cctas/profile.py`, `cctas/hooks.py`, `BINARY_FINDINGS.md` and native verification notes were consulted read-only. The executable hash agrees with this package's supported profile. Every address and calling convention used below was checked against the supplied executable's decoded instructions; the TAS tool is neither required at runtime nor redistributed. No seed forcing, playback, input control or state restoration is included.

All addresses below are **RVAs**, added to the actual executable module base. They are not portable to another build.

| RVA | Meaning and supporting native behavior |
| --- | --- |
| `0x0fc0c0` | MT seed, cdecl, one uint32 argument. Stores word 0, fills the next 623 words with `previous * 69069` modulo 2^32, sets index 624 and returns EAX 624 with plain `ret`. |
| `0x0fc100` | MT next, cdecl, no arguments. Twists when index reaches 624, tempers one word, increments index and returns the full uint32 in EAX. Return is at `0x0fc218`. |
| `0x25a1e0` | uint32 MT index; 624 is exhausted; 625 triggers the default seed 4357 before twisting. |
| `0x3a6670` | 624 contiguous uint32 MT words. |
| `0x1cdbf4` | Twist constants: 0 and `0x9908b0df`. Twist uses offsets 397 and 624. |
| `0x3912a8` | Pointer to a 16-byte descriptor: seed, mask, next-function pointer, seed-function pointer. These function pointers are checked during observation. |
| `0x39126c` | Native call counter incremented by RNG wrappers, not the observer's draw ordinal. |
| `0x10c407`–`0x10c451` | Initial descriptor construction: calls MT seed with 1234567, then publishes the pointer. Seed return RVA `0x10c42c`; guarded in rng-state-2. |
| `0x0fc220` | Outer seed wrapper updates descriptor seed, calls its seed function, then resets the native call counter. |
| `0x1116e0` | ActionRandom, opcode `0x30`. Four stack arguments: script state, opcode data, result pointer, abort pointer; `ret 0x10`. EAX return is 0; the AS result is written back to the operand cell. |
| `0x11177d` | Return address from the raw draw inside ActionRandom; identifies `random_n` as the caller source. |
| `0x0fc240` | `Math.random` wrapper: calls generator, increments native counter, masks and converts to single precision, then divides by single-precision mask. Actual result is in XMM0. |
| `0x0fc250` | Raw-generator return address inside `Math.random`; identifies its draws without hooking its custom floating-point return ABI. |
| `0x115e50` | Native integer conversion used by ActionRandom. |
| `0x10fac0` | Opcode dispatch call sequence; pushes four arguments in reverse order and invokes the handler. |

The tempering steps observed in MT next are XOR/right-shift 11, XOR/left-shift 7 masked by `0x9d2c5680`, XOR/left-shift 15 masked by `0xefc60000`, and XOR/right-shift 18. The reader's independent model reproduces these instructions. A conventional MT library with a different seed expansion would produce different states.

ActionRandom follows `script_state->[0]` to a VM, `VM+0x5c` to its shared Scene, and `Scene+0x104` to the active VM. The operand count is at `VM+0x4304`; the pointer array begins at `VM+0x2f64`. Its top entry points to the existing 16-byte RawValue `{object, type, reserved, payload}`. The hook copies the cell before execution and again after the original handler. It does not pop, push, convert or release a game value itself.

The original handler returns an integer cell with object 0 and type 4. Its conversion and draw rules are unusual:

- Undefined returns 0 without drawing.
- Integer uses its 32-bit payload; boolean conversion uses the low byte, not a normalized truth value.
- Float conversion uses CVTTSS2SI (truncate toward zero; invalid/out-of-range yields `0x80000000`). The observer derives the same value from the bits without changing the FP environment.
- String conversion uses native `atoi`; this build records its intern ID, up to 71 bytes of text, and the actual returned value, but does not claim to decode the converted bound for strings.
- Other tags take the native conversion's default 0 branch.
- Converted 0 becomes bound 1. Bounds at most 1 return 0 without drawing. Otherwise the original handler computes `(raw & mask) % unsigned_bound`. Negative converted integers consequently use an unsigned bound.

`converted_n` is derived from the verified primitive conversion rule, whereas `result` is read from the actual returned operand. Raw draws and the recorded mask independently check results where conversion is known. `Math.random` raw draws are captured, but its final floating-point return is **not** recorded. The instruction test verifies that the hook leaves that actual return unchanged.

## State, tick scope and completeness

A complete checkpoint stores all 624 words, index and descriptor/counter metadata. Checkpoints occur at first observation, after reseeds, and approximately once per second when root tick boundaries are observed. The reader advances the full state with every captured raw draw, so a continuous segment can recover state after any recorded operation or at a tick boundary. It checks outputs and later checkpoints against that reconstruction.

These are observed root-advance ticks, as documented in RESEARCH.md. A call inside an active matching VM update receives `(context,tick)` and the nearest selected AS call ID. Calls outside a matching scope are retained with `tick:null`; they are not assigned to the next gameplay tick. Multiple UI/loading contexts may have their own ticks. The first live RNG log had 24 unscoped root advances, so complete tick coverage must not be assumed. Multiple root advances in one node wrapper still have the existing JSON completeness warning; only the last has a post-node snapshot.

The generator is global, while ticks belong to contexts. Use the RNG stream's sequence order for reconstruction; timestamps can appear out of order because a record timestamp may be captured before a nested seed/draw completes. Do not sort these records by QPC. Native wrapper counters and descriptor seed are snapshots of those native fields: the outer seed wrapper resets its counter after the seed hook returns, and direct/lazy MT seeding need not update descriptor seed.

No claim covers activity before hooks activate, alternate generators, unobserved direct writes to the MT array, arbitrary script-local RNGs, or an absent tail. Periodic checkpoints can expose some mismatches but are not tamper protection. Concurrent mutations, descriptor changes, failed reads, drops and inconsistent sequence/output/state are surfaced. Later readable checkpoints can resynchronize analysis; they do not erase earlier coverage gaps. A clean `complete:true` concerns consistency of the recorded profiled RNG stream, not proof of every simulation tick or run validity.

## Overhead and storage

The three RNG detours are additional to the three gameplay hooks. They call the original routines once with unchanged arguments and preserve the return, observer FP state and Windows last error. Hooks copy fixed-size data into a separate bounded 16,384-entry queue. They do no heap allocation, JSON formatting, synchronous disk I/O or waits for the writer. Queue failure drops a record and increments a loss counter instead of delaying gameplay. Original game RNG access is never serialized by the logger.

The writer batches up to 128 binary records per write and flushes approximately every two seconds in the combined log. Each record is 128 bytes: a normal drawing `random(n)` uses a Draw plus RandomN record (256 bytes), a no-draw call uses 128, and a full checkpoint uses 4,352. String arguments have an additional record. This avoids per-draw JSON text, but heavy RNG use can still generate substantial data. The combined writer compresses each stream independently. Only boundary records from roots without gameplay are thinned. Checkpoints and draws stay enabled.

Every 256th raw draw and every 256th ActionRandom call samples observer helper time. JSON stats and the binary end marker report sample count, total QPC and maximum QPC. **This excludes the original RNG, wrapper/FP-save cost, periodic checkpoints and writer; it is not total overhead.** The first live sampler readings are documented in RNG_LIVE_CAPTURE.md; they do not cover total overhead. The queue-only Linux microbenchmark also does not measure Windows gameplay cost. Compare live timings with `rng_enabled=1` versus `rng_enabled=0` in the optional INI. RNG records are not sampled or restricted by the selected AS-call budget.

## Read or diagnose a capture

No Python or extra file is needed to capture. Python 3 is only needed to inspect the resulting files:

```powershell
python tools\rng_log.py "C:\path\telemetry-NAME.rng"
python tools\rng_log.py "C:\path\telemetry-NAME.rng" --calls
python tools\rng_log.py "C:\path\telemetry-NAME.rng" --calls --context 10 --tick 123
python tools\rng_log.py "C:\path\telemetry-NAME.rng" --state-at-tick 123 --context 10 --phase end
python tools\rng_log.py "C:\path\telemetry-NAME.rng" --state-at-seq 900
python tools\rng_log.py "C:\path\telemetry-NAME.rng" --require-complete
```

Replace names, contexts and ticks with actual values. State output includes all words, index and a SHA256 of index+words; it is not a game-save file. The script uses only Python's standard library. Exit 1 indicates parsing/consistency failure; exit 2 indicates a requested state is unavailable or required completeness failed. Missing clean end alone warns that the buffered tail may be absent.

For the next live test, replace only the DLL, play briefly on both mod maps and in a level, then quit the game normally. No STOP file is needed; old STOP files are ignored. After exit, expect final JSONL `stopped` with `stop_reason:"normal_process_exit"` and a binary End. Send the **matching JSONL and RNG files**. See NORMAL_EXIT.md for the bounded exit wait and current validation limits. Check JSON `rng_dropped`, `rng_read_faults`, `rng_overlaps`, `rng_descriptor_mismatches` and `rng_file_errors`; inspect the reader's warnings too. For isolated comparison, use `[telemetry]` / `rng_enabled=0` in `plugins\castle-telemetry.ini` and restart. `diagnostic_only=1` skips all hooks, including RNG.

## Binary format CCTRNG01, version 1

All integers are little endian. Header: magic[8] `CCTRNG01`, uint32 version 1, uint32 record size 128, uint64 QPC frequency, uint32 process ID, uint32 reserved, and 32 raw SHA256 bytes for the supported executable. Total 64 bytes.

Every 128-byte record has four uint64s (`seq`, `qpc`, `tick`, `call_id`), four uint32s (`kind`, `flags`, `context`, `thread`), then twenty uint32 `data` words. Unscoped tick storage is zero; absence is indicated by the Scoped flag. A two-word uint64 is low word then high word. The checkpoint ID namespace is separate from RandomN call IDs; selected AS call IDs reference JSONL.

| Kind | data word indices (unused words are reserved zero) |
| --- | --- |
| 1 State | 0 index, 1 native calls, 2 descriptor address, 3 descriptor seed, 4 mask, 5 reason (1 initial, 2 periodic, 3 reseed; 4 reserved), 6 word count 624, 7 next-function RVA, 8 seed-function RVA. call_id is checkpoint ID. |
| 2 Words | 0 first word offset; 1–19 words, with only the final 16 populated in the last chunk. Same checkpoint ID. |
| 3 Draw | 0 raw result, 1/2 pre/post index, 3 caller RVA, 4 descriptor address, 5 mask, 6/7 pre/post native calls, 8–9 draw ordinal, 10 source (0 native, 1 random_n, 2 math_random), 11–12 parent AS call, 14 descriptor seed. call_id is enclosing RandomN ID or 0. |
| 4 Seed | 0 seed argument, 1/2 pre/post index, 3 caller RVA, 4 native calls, 5 descriptor address, 6 descriptor seed, 7 mask. call_id is enclosing RandomN ID or 0. |
| 5 RandomN | 0 VM; 1/2/3 argument object/type/bits; 4/5/6 result object/type/bits; 7 converted n bits, 8 unsigned effective bound, 9 draws inside handler, 10/11 pre/post index, 12/13 pre/post native calls, 14 mask, 15 active AS function pointer, 16–17 parent AS call. |
| 6 TickBegin / 7 TickEnd | 0 index, 1 native calls, 2 descriptor seed, 3 mask, 4–5 draw count, 6–7 seed count, 8 descriptor address. |
| 8 End | 0–1 draw count, 2–3 RandomN count, 4–5 seed count, 6–7 drops, 8 read faults, 9 overlaps, 10 descriptor mismatches, 11 informational initialization observations (rng-state-2); 12–13 sampled helper count, 14–15 total helper QPC, 16–17 maximum helper QPC. |
| 9 StringArg | 0 intern ID, 1 string status (0 failed, 1 complete, 2 truncated); words 2–19 contain 72 bytes including terminator, byte-preserving text. call_id matches RandomN. |

Flags: 1 scoped, 2 read fault, 4 concurrent, 8 argument readable, 16 result readable, 32 primitive bound derived, 64 undefined bypass, 128 descriptor mismatch, 256 incomplete end, 512 verified initial descriptor construction (rng-state-2). The last flag is informational and does not waive warnings outside that exact initial seed/checkpoint scope. Caller RVA `0xffffffff` means outside the executable. Ordinary completion requires a flushed End. auto-stop-1 requests this automatically on the supported normal exit path and waits up to three seconds; inspect End and counters to confirm completion.

## Reproduce compiled-hook verification

After building, on Linux with GNU objdump and LLVM-MinGW tools available:

```bash
python3 -m pip install pefile unicorn
python3 tools/emulate_rng_hooks.py --exe /path/castle.exe --text /path/cc-text-preferred.bin --dll bin/dinput8.dll --nm /path/llvm-mingw/bin/llvm-nm --output build/rng-hook-fixture.rng
```

Use the normalized decoded text described in TESTING.md. The test requires the matching `.dll.debug`; it reads compiler-generated Context/Frame layouts rather than guessing them. It maps actual game instructions and compiled hooks at two executable bases, testing an already published descriptor, the actual seed-before-publication constructor, and an unexpected null descriptor, with synthetic VM/TLS/queue memory and stubbed Windows/CRT I/O. It does not exercise Windows loading, MinHook installation, thread scheduling or real game performance. The generated RNG fixtures are explicitly synthetic test captures.

# First live RNG capture — 6 December 2026

The matched `telemetry-20261206T112941-20656-882326595284.jsonl` and `.rng` files were produced by **rng-state-1**. They establish live native RNG observation in the user's modded Castle Crashers installation, alongside the earlier gameplay milestone. Both files have clean stop records: the STOP file worked.

## Verified observations

| Check | Result |
| --- | --- |
| Raw RNG outputs | All 7,731 match reconstructed native MT state |
| `random(n)` calls | All 7,816 have readable arguments/results and pass the verified conversion/result checks |
| RNG call inputs | 7,802 integer and 14 float arguments; 86 calls consume no draw |
| Full state | 206 complete checkpoints; all 205 subsequent comparisons match reconstructed 624-word state and index |
| Tick-state checks | All 23,654 begin/end indices match reconstruction |
| RNG scope | All `random(n)` calls have observed tick associations; 7,815 belong to gameplay context 10 and one to context 3 |
| Calls per tick | Calls occur in 1,471 distinct context/tick pairs; maximum 106 calls in one pair |
| Other RNG activity | One native raw draw outside an active tick, and nine reseeds (seven outside a tick); retained explicitly |
| Capture loss/errors | Zero gameplay/RNG drops, failed reads, thread skips, context overflows, RNG overlaps and file errors |
| Existing gameplay milestone | 3,607 complete player records; 16,785 complete enemy records; 526 paired readable damage calls (496 with six arguments, 30 with three) |
| Clean completion | JSON `stopped` and binary End present; matching process ID, clock frequency and final RNG event counts |

The stream has no missing sequences, raw-output mismatches, checkpoint mismatches or unpaired `random(n)` records. Its full MT state can be reconstructed throughout the captured sequence. This is a statement about the observed generator, not proof of arbitrary alternate generators, external direct memory writes, activity before hooks, or every simulation boundary.

No `Math.random`-classified draw or string argument occurs in this live capture; those paths are not newly live-validated by it. All `parent_as_call` fields are zero: the capture does not demonstrate nesting within selected AS call traces. The native function pointer is recorded, but arbitrary enclosing function names are not decoded by the RNG hook.

## Scene names and timing

The log records `lobby`, `map`, `mapsoulfly`, `level14`, `soulflylevelbonus1` and `soulflylevel30`. Both map names receive the map classification. Loading precedes loaded state on the observed transitions, including map-to-map and reloading the same scene. Only three snapshots have unknown classification during initial loader/name setup; the prior callable-reference bug no longer leaves the entire run unknown.

Gameplay context 10's median root-advance interval is 33.3445 ms (approximately 29.99 Hz). Maximum measured entity/scene snapshot work is 0.8153 ms. The RNG helper sampler reports 60 samples, 137 QPC ticks in total and a maximum of 6, at 10,000,000 ticks/second. It excludes wrapper/FP-save work, periodic checkpoints, original RNG and writer cost. These measurements do not establish zero slowdown or total observer overhead; that requires a controlled comparison.

There are 24 unscoped root advances in the gameplay diagnostics. Every recorded `random(n)` call still has a tick association, but whole-game tick coverage must not be inferred from that fact. Other UI/loading contexts also advance and have separate counters.

The files cover approximately 199 seconds after the first observed tick. JSONL is 24,766,479 bytes and RNG is 5,915,584 bytes. General log compression remains separate from this startup correction; this build does not claim a file-size reduction.

## Why the older reader reports incomplete

The only RNG warning is three descriptor-mismatch observations during the initial seed. Binary records 1 (initial checkpoint), 35 (seed) and 36 (post-seed checkpoint) see a null descriptor pointer. All flagged checkpoint word records belong to those two headers. No later descriptor warning occurs.

The first seed is 1,234,567, with index 625 → 624 and caller RVA `0x10c42c`. Disassembly confirms the exact order:

| RVA | Original native operation |
| --- | --- |
| `0x10c407` | Push seed `0x12d687` (1,234,567) |
| `0x10c40c`–`0x10c421` | Fill the allocated descriptor's next function, mask, seed function and seed |
| `0x10c427` | Call MT seed at RVA `0x0fc0c0` |
| `0x10c42c` | Return from seeding and remove its argument |
| `0x10c42f` | Reset the native wrapper-call counter |
| `0x10c44b` | Publish the descriptor pointer to global RVA `0x3912a8` |

The logger correctly captured seeding before the last operation. Its rng-state-1 rule incorrectly treated every null descriptor as unsupported, so it carried that startup warning into the End flag. This is a diagnostic-classification defect, not an RNG-output mismatch. The input files are unchanged; the reader preserves their original incomplete marker and explicitly reports the recognizable initial seed.

## Correction in rng-state-2

The DLL now labels a missing descriptor as initialization **only inside the exact guarded first-seed call**, requiring the known caller, seed, pre-index 625, native call counter zero, no prior observed draw/seed and no observed overlapping mutation. It records informational flag 512 and `rng_initialization_observations`; unexpected missing descriptors retain the existing mismatch flag/counter and incomplete status. The 74-byte constructor sequence is added to the masked executable guards (21 regions, 1,531 bytes total).

The updated compiled DLL was tested against the actual constructor instructions, the normal already-published descriptor path, and an unexpected null descriptor with the same seed/index but a different caller. All three cases passed at executable bases `0x400000` and `0x50000000`. Known construction produces three informational observations and a complete synthetic capture; unexpected null still produces three mismatches and an incomplete capture. Original outputs, full state, stack/register/LastError checks, scopes and `Math.random` return checks also pass. The tests use synthetic memory and stubbed Windows I/O; the correction itself has not yet been run in the live game.

The rng-state-2 correction retained the earlier installation and manual STOP behavior. The current auto-stop-1 release retains that correction and instead finishes on normal game exit (see NORMAL_EXIT.md); STOP files are ignored. A fresh current capture should show `build:"auto-stop-1"`, typically three initialization observations at startup and zero descriptor mismatches. Older rng-state-1 captures remain usable for state reconstruction even though their historical completeness warning is retained.

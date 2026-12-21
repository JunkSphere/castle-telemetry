# Validation and remaining checks — 2026-12-14

## Version 0.6.9

The Rust release suite passed 104 default tests. The separate level58 regression opened the supplied vanilla artwork log. Studio read context 10 at ticks 4701, 8631 and 4701 again. It matched eight enemy cookies and depths at tick 4701. The 254-frame enemy movies had retained a one-frame placeholder ID from the level dictionary. Their subtrees were excluded from level rendering. The two visits produced identical counts. At tick 8631 it matched seven level actors and clipped five visible leaves against five mask placements. The software renderer drew the Studio UI at both ticks from the original artwork recording. The stray level objects and solid black rectangles seen in the report were absent.

One object was still unavailable at both ticks. Symbol 146 uses a custom level tag and has no corresponding entry in the embedded shape or sprite tables. The supplied capture closed normally with no dropped events. None of its 8,112 level58 tick-end records with players reported a partial placement traversal. Game files and test recordings are excluded from release ZIPs.

### Reproducing the checks

Run `cargo test --release --locked` in the Studio source directory. To exercise the real recording set `CT_VANILLA_LEVEL58` to the local 155704 artwork log and run `cargo test --release --locked --bin castle-telemetry-studio level58_actor_and_mask_regression -- --ignored --nocapture`. The provided UI mesh test accepts `CT_UI_SESSION`, `CT_UI_CONTEXT`, `CT_UI_TICK` and `CT_UI_DUMP_DIR`.

Studio for Windows was cross-compiled. Tests ran on the build host. The Windows executable and gameplay have not been run here. The plugin and helper remain a matching versioned pair. This viewer change also works with the 0.6.8 recording format.

## Version 0.6.8

The 102 default Rust release tests passed. Formatting and Clippy passed. The native test programs covered transforms, input data structures, scene boundaries, artwork worker startup, queue integrity and the display list. The new C++ fixture checks stage siblings through two nested game clips, an unrelated ancestor, child removal, hidden parents, repeated symbols with independent frames and broken links. Rust consumes the same wire bytes. The existing plugin loader passed the emulation test with stubbed Windows system calls.

All 62 supplied vanilla level files passed extraction and symbol-table round trips. Eight modded scene PAKs matched the corresponding recording fingerprints. Those eight passed a separate extraction test and were embedded together in a controlled session. The modded level14 had 56 shapes, 55 sprites and 5 outer placements. Its 28-frame body rendered 23 distinct images both alone and inside its one-frame parent. The vanilla level14 used a different symbol ID. All IDs are resolved from the current scene.

The headless Studio interface opened the right panel, selected artwork and stepped a preview without moving the session. Separate tests exercised shape and sprite selection from a recording. The end-to-end check used controlled placement pages and the matching local PAKs through the converter, artwork helper code, session reader and Studio draw meshes. Two instances of one static symbol plus a different slope produced three textured quads sharing two textures. Removing one instance kept the other two quads. A partial page yielded none. Hidden parent and leaf tests retained only the visible copy. Two identical authored poses produced matching draw meshes, a different pose changed them, and returning to the first pose reproduced the same mesh.

### Testing in the game

1. Close Castle Crashers. Replace only the old telemetry DLL and matching artwork helper in `plugins`. Leave the loader and ping fix alone. Check that `scenery=1` and `auto_artwork=1` if using a custom INI.
2. Make a short recording with a visible background and a moving object. Exit normally. Open the new artwork copy from `telemetry-logs\with-artwork` in the matching Studio.
3. In **Positions → Art library → Placements**, check that the stage has siblings outside the inner gameplay clip. Look for nested frame changes while stepping. Compare against video. Check a previously collected pickup. A missing tree is inconclusive.
4. In **Symbols → Shapes**, try an individual static shape. Check that disabling it hides all uses. Reset visibility. In **Placements**, disable one copy and leave another visible. Uncheck only **Animal orbs** in **Entity labels**. The sprite should remain selectable.
5. Check **Session** for missing events. Inspect a tick using `castle-telemetry-studio-v0.6.8.exe tick recording.cctlog --context 10 --tick 859` with context and tick values from your recording. Look for `display_tree` and tick-end flag 1024. See FORMAT.md for page details. Raw logs are sufficient to diagnose missing samples.

### Still unverified

There was no live Windows game session with this build. Native display ownership, matrix orientation, camera registration, depth, object visibility, frame timing, file size and performance need field checks. Live samples may be incomplete. The collector has a separate placement budget and does not change gameplay state or execute level scripts. Previous test reports below describe their respective versions only.

## Studio and plugin 0.6.7

The Rust release suite passed 94 tests with no failures. Formatting and Clippy passed. The suite skips 17 optional tests by default. Separate runs checked a Crusades scene and sprite preview, character selectors in two player PAKs, five movement, animal and projectile fixtures, and the parser comparison. Native checks passed for the recording fixture, 32-bit plugin contract, the cc-plugins loader with simulated OS calls and six cases for the artwork helper launch.

### Checking a range

Open **Analysis → kill cactus finger grope → Tick range**. Choose a scene visit or enter an inclusive interval. Each replacement is counted once. The active interval ends on the last matching sample. A recorded clear, loss of observation or replacement is a separate event. When the list includes a partial match, **In range** goes to its first tick in the selection and **Spawn** still goes to its actual spawn. Copies of the results include both sets of bounds.

A recorded test scene yielded five snapshot candidates. For ticks 1039 to 1040 the active search returned three, while the spawn search returned none. For just 1040 the active search returned two. The third actor had cleared `wander` on 1040. A query for spawns on tick 1002 alone found all three replacements. A synthetic UI test clicked the range controls, changed the playhead, selected a partial match and switched filters. Further tests cover prior movement, camera reversals, clearing, chain generations, different contexts, reversed ranges, missing evidence and false positives from juggles.

### Loading and artwork

The test scene contained 129 placements. Its 48-frame preview of `comet1` had multiple distinct rendered frames after serialization and loading. Rebuilding two artwork recordings preserved both the decompressed gameplay and RNG SHA-256 digests in each file. The analysis reports before and after the artwork rebuild matched. Older recordings may need **Reference scenery**. An authored preview is independent of the recorded playhead.

A parser-stage comparison covered 275,733 records and 595 discovered fields. Two sequential passes took 2.24 and 2.26 seconds. Two four-worker passes took 0.97 and 1.63 seconds. The parser checksums, byte counts, record counts and field counts matched. These figures cover parsing and field discovery on this host. They do not measure end-to-end Windows load time.

### Remaining checks

Studio and the helper were cross-compiled for Windows x64 and the plugin for x86. The playback checks used the same Rust code on the build host. Actual game launch, performance, role evidence, new scenery sampling and effects in a live Windows game still require a field test. The loader test uses simulated OS calls. Candidates from old recordings cannot establish what happened between two sampled ticks. The public ZIPs contain synthetic examples and exclude game PAKs and personal recordings.

## Earlier validation runs

This is a testable alpha, not a claim of verified operation on every community machine or mod.

## Completed

- Native DLL cross-build: LLVM-MinGW UCRT 20261202, Clang 23.1.7, 32-bit i686. PE exports/dependencies/ASLR/NX and the 22 guarded regions (1,596 bytes) pass the existing artifact checker.
- Real supplied cc-plugins loader instructions accept the compiled plugin exports and initialization ABI in the emulator. Pin-before-worker, completion-event-before-worker, duplicate initialization and deinitialization checks pass. OS APIs/worker execution are stubbed in this check.
- Compiled RNG hooks plus supplied native RNG instructions pass six emulator cases (two executable bases × three initialization modes), each with 1,559 draws, 264 random calls and six checkpoints. They preserve the tested register/stack/LastError contract and expected MT/Math.random behavior. OS/TLS/file I/O are controlled stubs, not gameplay.
- Compiled normal-exit hook plus supplied native exit-tail instructions pass 32 scenarios across two bases, including timeout, failure, worker-self-exit, cdecl forwarding and no-wait deinit. This is not a Windows scheduling test.
- Existing 19 Python tests and native C++ property/identity/queue, RNG and scene tests pass. Added camera-bound tests reject missing, reversed and non-finite bounds.
- Rust format tests cover cross-frame JSON/RNG streams, CRC errors, invalid lengths/sequences, truncated tails, exact split/rejoin, size limits including headers, missing/corrupt/duplicate parts, overwrite refusal, relative CLI paths, legacy camera absence, filtering without mutation, known MT outputs and absent-state/gap handling.
- Native egui headless interaction tests exercise camera dragging and re-centring, next-tick selection, missing-camera messaging and all inspector tabs. An optional mesh-export test was run and its software rendering inspected. These use explicitly synthetic state, not captured camera evidence.
- Linux and Windows x86-64 viewer executables compile. Rust formatting and Clippy checks pass. The optional GitHub Actions workflow was written but not executed remotely.

## Supplied real capture: lossless and RNG comparison

The December 10 capture has 4,653,951 gameplay JSONL bytes and 1,884,224 RNG bytes, totalling **6,538,175 bytes**. The C++ writer was exercised directly with interleaved input and deliberately awkward flush boundaries; Rust extracted both logical streams with identical SHA-256 hashes to their originals.

| Encoding of the same existing data | File bytes |
|---|---:|
| Original JSONL + RNG | 6,538,175 |
| C++ DLL writer, forced frequent small flushes | 615,534 |
| Rust importer, 256 KiB stream frames | 380,037 |

Those sizes exclude new camera observations, which were absent from the source capture. Actual recording sizes depend on scene activity, custom properties, RNG volume and flush frequency. The measurement demonstrates lossless compression, not the final size of a future play session.

The Rust reader found 4,101 context/tick pairs, 1,433 gameplay tick ends, 5,439 entity records, 66 selected call entries and 66 exits, 1,948 random(n) calls and 1,942 raw draws. It matched all 1,942 native MT outputs, 8,202 tick indices and 76 subsequent full checkpoints. Reconstructed 624-word states at ten context-10 tick boundaries (150, 300, 450, 600, 750, 900, 1050, 1200, 1350, 1433) matched the independent existing Python reader exactly. This capture's existing normal-exit closure was clean.

The earlier December 6 capture also passed byte-exact conversion, extraction and split/rejoin: 30,682,063 original bytes became 1,548,224 bytes. Its historical RNG descriptor/incomplete flags are retained and shown as warnings; importing does not hide or repair them. It was stopped using the older mechanism, not the new normal-exit hook.

## Not yet established

- Live **compact-1** execution in Castle Crashers, including its combined writer, new camera properties and performance during actual gameplay. The earlier auto-stop-1 normal-exit path was live-confirmed; this release retains it but changes the writer.
- Camera properties in every modified PAK, or exact visual agreement during rotation, shake, zoom transitions or interpolation. The rectangle represents logical script bounds, not pixel-perfect rendering.
- A real Windows desktop launch of Studio or a native Linux display session in this environment. Linux command-line execution and native egui headless rendering/interaction were tested. Native display creation was unavailable in the sandbox. GPU drivers, desktop dialogs and high-DPI behavior need user testing.
- Windows MSVC builds, broad distro compatibility, very long/large-session performance and multi-player edge cases. The provided Windows executable is a GNU-LLVM cross-build.
- Authenticity, cheat detection, complete observation of every game subsystem, or external writes/alternate RNG generators. Consistency checks cannot establish those claims.

## Local acceptance test

1. Keep the previous DLL as a backup, close the game, and replace only `plugins/castle-telemetry.dll`. Keep the existing loader/ping-fix mod.
2. Record a short session: world map, one level, movement/scrolling, damage, enemy spawning, return to map, then normal quit.
3. Confirm one new `.cctlog` exists under the executable's `telemetry-logs` folder. Open it in Studio. Inspect Session for closure and warning/counter data.
4. Check player/enemy x/y/health and IDs; inspect paired damage calls and per-tick RNG. Confirm actual camera values in `camera_state` and compare the dotted rectangle with video.
5. Drag the view, re-centre, scrub backward/forward, change context, and toggle display fields. No recording should change.
6. Note the current limit. Set **Split for sharing** to `0.5` MiB and split a recording larger than 1 MiB. Confirm that each part is at most 524,288 bytes including its 128-byte header. Repeat with `split --limit 524288` in a separate folder. Open a part with all siblings present, then move one part aside and confirm a missing-part error. Restore the part and your previous limit. The default is 20 MiB (20,971,520 bytes).
7. For byte-level regression on an old recording, run `python tools/check_roundtrip.py --studio PATH_TO_STUDIO PATH_TO_OLD.jsonl`. This preserves originals and tests conversion, extraction and sharing parts in a temporary folder.

If the game fails to start, remove only the new telemetry DLL and retry. Retain any `.cctlog` diagnostics. If camera data is missing, report the camera flags/property statuses and the scene/mod name; guessed offsets or fallback camera sizes are deliberately not used.

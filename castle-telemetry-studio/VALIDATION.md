# Validation and remaining checks — 2026-12-15

## 0.7.1 update and interface checks

The default tests use a mock download source, temporary directories and raw Deflate streams. They cover range and full responses, changed and unchanged packs, game folder opt-in, a matching plugin pair, a late destination conflict and rollback, cancellation, corrupt or truncated downloads, unsafe filenames, bad release tags and mismatched digests. The ignored `release_zip_ranges` test in [src/update/tests.rs](src/update/tests.rs) independently checks the final ZIP, extracts all eight entries using the actual updater, verifies their SHA-256 checksums and validates the pack indexes and labels.

The core suite passed 107 tests. Two additional tests opened the distributed packs, verified every page in Vanilla and Troll Mod, loaded the three mods’ sound files and tested detection against level fingerprints. The Troll Mod 5.1.2 pack contains 7,164 artwork entries, 62 sound effects, 33 music tracks and one reference page. Its 145 level fingerprints and 53 game file fingerprints matched the source archive. The pack covers all 95 supplied audio files, including 29 with extended XWMA headers. The tests check file contents and the audio descriptors Studio passes to Windows. Listening tests still require Windows.

The release tests verify the ZIP ranges and simulate a missing Troll Mod pack and an older game plugin pair. Run them with `CT_RELEASE_DIR` pointing to the release directory and `CT_PACK_DIR` to the four resource packs. Use `cargo test --locked --lib update::tests::release_ -- --ignored --test-threads=1`. See the [maintainer checklist](../PUBLISHING.md) for live Windows and GitHub checks. Older results below refer to their own versions.


## Version 0.6.17

The two file tools now show their instructions and chosen paths directly in Studio. The Windows executables and plugin were cross-compiled. The GUI tests use egui headlessly. The native Windows file picker, graphics driver and live game remain untested here.

* The file tool tests exercise both toolbar buttons, the Steam example path, cancelling before any file is written, 800 × 500 controls and the **Add artwork…** action on the recovery banner.
* An interrupted synthetic recording was opened through the reader thread. The recovery worker saved a separate file, reopened it through tick 6, retained the recovery note and offered to add artwork. A separate test continued through the art worker with a real level14 PAK. The new file reopened with the level and the recovery note. The original remained unchanged.
* To repeat the optional real-asset test, point `CT_GUIDE_LEVEL14` at a compatible local `level14.pak` and run `cargo test --locked --bin castle-telemetry-studio gui::file_guide -- --include-ignored` from the Studio directory.
* The normal and insane mode label was checked against a separate interrupted recording. The index agreed with saved tick-end values through both changes, and left unknown readings unset.

## Version 0.6.16

The Windows programs were cross-compiled. The 154 enabled tests passed on the test host. The added tests cover typed readings and missing data, changes within a scene and agreement between the selected timeline row and its difficulty label during a pending detail read. The display test used egui headlessly. Live Windows rendering and in-game operation still need local confirmation.

The recovery test on a supplied interrupted capture retained the last complete tick. The recovered file reopened and the reader could display that tick. Recovery cannot restore unwritten events. To rebuild artwork use **Auto artwork…** on the recovered copy with matching PAKs. A clean container end on a recovered copy is independent of evidence of a normal game exit.

## Version 0.6.15

The full Windows release puts both immutable 0.6.14 artwork packs under `resource_packs` alongside the versioned Studio executable. The loader checks each filename independently. The Art packs menu reports file presence. It verifies pack indexes and content hashes when using the data. The DLL and helper use the new release version with unchanged capture behaviour.

* All 151 enabled Rust tests passed. One existing headless rendering test needed to discard its texture output after drawing. Its assertions about the visible animal orb and hidden label are unchanged.
* The optional `verify_distributed_packs` test opened both real indexes and verified every content hash in 17,254 vanilla entries and 7,143 additional CCTrollMod entries. Run the library test executable with `--ignored --exact vanilla::tests::verify_distributed_packs` with the pack folder beside it to repeat.
* A CLI test embedded a PNG and two shapes from the actual packs into a synthetic session. Linking and restoring the recording reproduced the input bytes in the bundled, mixed and old locations. The executable directory had spaces and a non-ASCII name. The launch directory contained bogus copies of both packs. A missing Troll Mod pack left vanilla usable. A damaged bundled pack produced an error even with a valid old copy.
* The test host ran the Rust tests and CLI locally and cross-compiled the three Windows files. Check on Windows by extracting the full ZIP, opening Studio from a shortcut, and selecting **Art packs**. Both entries should say **Found**. Hover over each to see its path. No game changes are needed for this test.

## Version 0.6.14

The Windows targets were cross-compiled. The test host did not run the native DLL inside the game or exercise the real Windows graphics driver. Portable tests do not establish hook timing in a live game. Use the Windows acceptance steps in the native source.

* All 150 enabled Rust tests passed. Ignored tests require specific recordings or local PAKs. The GUI harness exercised the custom editor and theme selector, preview navigation, keyboard controls, profiles, gate fixtures, formula history and missing cells.
* The optional `local_graph` test on the linked 214016 recording ran all eight presets for ticks 1–30000 in the preferred context. Both health and rolling DPS produced defined data. Direct tick reads at 25160–25190 produced P1 health and the entity count.
* A full artwork test compared the two uncompressed gameplay and RNG streams and the decoded artwork manifest after a link and restore. All 2,626 image hashes, image contents and manifest fields matched, ignoring storage offsets. The original rebuilt recording took 269,080,972 bytes. The linked version took 117,400,878 bytes. The pack includes atlas pages from this very session, so these are favourable conditions. Other logs may save substantially less.
* A four-scene fixture using the supplied CCTrollMod data exercised both packs and 392 references. After restoration the 591,209-byte file was identical byte for byte. The linked file was 148,621 bytes. A separate executable without the packs refused restoration and identified the required file.
* The optional example `cargo run --release --example recording_audit -- run.cctlog > coverage.tsv` runs the Studio session reader, placement parser, ownership checks, leaf probes and actor selector across a file. Place the referenced packs in the resource_packs folder beside the built example. It reports selector outcomes and counts, not rendered pixel diffs. Local actors, separate actor movies and popup fallbacks can still draw without an ordinary atlas match.


## Version 0.6.13

### Release checks

* The release Rust test suite passed 137 tests with 27 optional diagnostics or local-data tests ignored by default. Clippy passed with warnings denied. Eleven portable C++ checks passed, including the item checkout, attribute, display and queue checks and the mock artwork worker. The x86 Windows DLL passed the executable profile, dependency, export and guard checks. The DLL and x64 viewer and helper were cross-compiled. A live Windows game run remains necessary.
* An extra parser comparison on the supplied session produced identical results with the sequential and four-worker readers over 2,765,198 rows and 3,780,279,468 decoded bytes. The original file had 38,857 indexed ticks. On this host two development runs opened the original file in 8.13 and 7.79 seconds, compared with 10.88 and 10.21 seconds on 0.6.12. These are local observations. They do not measure Windows rendering speed or in-game DLL overhead.
* Reprocessing the 214016 session with the matching vanilla assets changed the file from 326,721,782 to 269,080,972 bytes. The decoded gameplay and RNG streams matched exactly. Gameplay SHA-256 was `40b3bce2050f0e070cad3d755cb2297a551ff920bd91db8fd7bd57c861ab1028` and RNG SHA-256 was `c3249380fcf0f1890605d6f70805789120aac5b0d9d7719b19f7e300ece11abf`.
* A truncated copy recovered through level41 in context 24, tick 20713. The tool identified an interrupted tick 20714. That is the last saved evidence, not a fault address or a claim about the exact time of a crash.
* The older context 24 analysis returned 365 observed item lifetimes and excluded 43 HUD copies. The tick 22806 range returned one coin, slot 163, UID 10059, first seen at 22724 and last seen at 22978. No confirmed source was recorded. A controlled chest case kept the source and random selection separate. Legacy blinking drops can have several UIDs. This is not a count of confirmed physical spawns or collections.
* Controlled paranoid archive checks against MAIN, FX and lobby found 206, 652 and 121 action-bearing tags respectively. Exported digests and record counts were checked. This demonstrates the included payloads. It cannot establish that every movie load or VM action was observed.

### Visual checks

Studio's headless UI output was checked with actual gameplay and rebuilt artwork. The scorpion's nested rotation and replacement fall clip were checked at 18085 and 18099, Painter brush colour at 23343, 23344 and 23349 and finishing pose at 25176, Wizard shield at 33659, dispersed death art at 34216 and credits at 35532. These checks used the supplied recording. There was no simultaneous game video for a pixel comparison.

Separate controlled display-tree tests used the supplied FX dictionary. They exercised coin animation, a paint swirl reaching its empty frame, and weapon 51 in three orientations with both component shapes rotating together. The old log lacks the exact inner frames or rotations for those examples. New live capture and comparison are still required for pickups, special effects, frame budgets, hit tests, original HUD, lobby, menu layers, arbitrary modded movies and paranoid coverage. See ARTWORK.md for the underlying observations and limitations.

## Version 0.6.12

The Rust release suite passed 124 tests. The ordinary suite left 26 asset-dependent or diagnostic cases disabled. Six additional checks passed with the supplied local data, including the level6 font and waypoint import, stage round trip, vanilla animal and item extraction, independent overlays, combat overlays and the previous artwork and critical-hit regression case. Clippy passed with warnings denied. The eleven native tests passed, including the Windows API mock for the artwork worker. The compiled x86 plugin passed the PE export, dependency and executable profile check. This build was cross-compiled. It has not been run inside a Windows game process here.

### Playback evidence

* Recording 213044, context 10, level6 tick 990 showed the bubble text and a blue X. The independent UI test checks the texture IDs for the shadow, BSP artwork and waypoints under four toggle combinations. The log supplies 24 BSP placements and five waypoint placements in this level. All five level6 text leaves and its marker bitmap had nonempty ink.
* The same session's tick 1109 showed a recorded camera angle of −0.6 degrees. The horizontal edge of a scenery texture measured from the rendered mesh tilted by that angle, with the viewport frame stationary. Playback reads the final recorded angle only. A new recording is needed to check the additional timer and intensity fields.
* The rebuilt gameplay stream contained 1,496,124,481 decoded bytes and the RNG stream 6,495,680. Both SHA-256 values matched the input. Two rebuilds produced identical complete files.
* The previous 201231 recording still displayed 24 visible BSP segments at tick 1550 with the camera toggle both off and on. The previous damage, critical hit, smoke and fire checks passed.

### Outstanding live checks

1. Launch with the matching plugin and helper. Visit the map, select a level and return to the map. Verify that placements appear and that the dotted stage perimeter follows the recorded pan. The loader ancestry, sibling inclusion and viewport conversion passed controlled tests. The original recording predates this capture, so only its separate library preview was verified visually.
2. Compare the screen shake with a simultaneous video and inspect the camera fields. The camera counter or intensity can be unavailable in mods that rename those properties. The playback toggle defaults to off.
3. Check any modified level with custom glyphs and multiple languages. Static authored text is supported within the documented font and layout subset. No evidence in the old stream identifies every final localised string.

The previous release notes below document their own test inputs.

## Version 0.6.11

### Automated checks

The release tests cover recorded health, simultaneous calls on the same target, early returns, overkill, raw damage, two-sided binomial and mixed-rate distributions, ordered actor writes, sprite navigation, dropped playback ticks, per-value digit selection and range endpoints. Use `cargo test --release --locked` and `cargo clippy --release --locked --all-targets -- -D warnings` in `castle-telemetry-studio`. The extra tests below require the owner's private 201231 recording, rebuilt from its matching data. No game content is shipped in the software or source packages.

```powershell
$env:CT_UI_SESSION = "C:\path\telemetry-201231-art-v0.6.11.cctlog"
cargo test --release --test selection -- --include-ignored --nocapture
cargo test --release --bin castle-telemetry-studio -- --ignored terrain_and_real_combat verified_art_and_crit --nocapture
```

* Context 10, ticks 1723–7110. Confirmed 487 one-in-50 melee rolls, 7 crits, 5 on zero HP. One call could not be verified as a roll. The expectation is 9.74, the central 95% interval is 4 through 16 and the two-sided p-value is 0.514525. The 0.6.10 log has snapshot chances. The new plugin also reads the attacker's chance at call entry.
* Attributed game numbers total 20,001. Of those, 11,483 occurred at zero HP and 1,451 exceeded remaining HP on finishing hits. Measurable damage is 7,067 HP over 179.6 seconds, giving 39.35 DPS. One attributed call lacks a usable measurement. The displayed amount caps the estimate in old captures. New captures can use paired pre/post HP.
* Tick 1638 (index 1637) shows the gold 10 countdown, without a critical badge. Tick 1884 has a genuine critical popup. Tick 4196 shows red, green and purple vials. Tick 5200 has 15 resolved smoke placements and 5 fire placements. The four vanilla poison overlay clips were separately exercised with synthetic playheads. All 85 selectors mapped, including five empty frames. A live poison status sequence was unavailable.
* A grounded brute's nested 11-frame clip has a literal stop on frame 7. The parent holds through 4375 and changes at 4376. The level6 transformation at 1629 uses a 510-pixel wide tile, previously 144. The tested brute pose is 324 pixels wide, previously 128. An explicitly recorded nested selector takes precedence. Multiple independent child timelines without counters can still have a static root image.
* BSP and camera guides were checked above the last textured mesh at ticks 1550 and 3461. The desktop CPU-only check decoded and drew 240 frames of level58. One run with the same original art gave a median 9.80 ms, 95th percentile 15.08 ms and two frames over 33.33 ms. Cold loads can still stall. This is not a Windows GPU or real-time capture measurement.
* E4 UID 747 has a clear marker on each tick 2492–2495. End values are false on 2492–2494, then true on 2495. The original log proves an intra-tick clear followed by true at 2495. Script and RNG evidence is consistent with a transient true at 2493 and 2494, but the old recording cannot prove each assignment. The observed slot chain ends at 2492. The new ordered trace requires a fresh recording.
* The plug-in passed the PE checks and the supplied loader emulation. The compiled observer and the supplied x86 setter were exercised together at two image bases. Direct changes, a repeated write, the original game-side result, order, QPC, stale identity, inactive tick and disabled-field handling were checked on synthetic memory. The portable C++ wire test is `castle-telemetry/tests/within_tick_test.cpp`.

### Export checks

Six independent exports spanning 72 recorded ticks were reopened and compared tick by tick with the source, including a one-tick excerpt and the level transition. The final tick of each excerpt was exported again and checked. Expanded actors, appearance and input mappings, camera and display rows, AS calls, in-scope random records and RNG state matched. Exports kept all their original tick numbers and only the requested context.

The longer excerpt covering ticks 1629–5200 contained 3,572 ticks. Its selected combat report matched the source over 1723–5200. It opened without warnings and passed RNG validation. Splitting produced three parts of 19,000,000, 19,000,000 and 9,219,348 bytes, then rejoining reproduced the original bytes. Exporting 4188–4203 directly from the split set also produced the same displayed tick data at 4196. A one-tick analysis retains the observed player even when there is no prior HP sample.

### Windows smoke test

1. Install the plugin and helper together and load a level. Confirm the ping fix still loads. Close normally and open the new artwork recording.
2. Pause on a moving enemy, click the label and filter `wander`. Try **All actors**. Multiple writes should have distinct order numbers even if the final value is unchanged. Check for partial-trace warnings.
3. Open **Analysis → Critical hits** and change the range. Confirm a non-melee attack contributes no crit trial. The observed method assumes vanilla MAIN. A mod with a different melee test can produce incompatible evidence.
4. Select and save one tick, then an interval spanning a scene change. Close the original, reopen both clips and check first and last tick, inputs, artwork, crit markers and RNG state. An excerpt cannot supply events outside its boundaries for history-based analyses.
5. At 1× playback, reset the dropped frame counter and compare two passes through a busy section. Test `intra_tick=0` separately if recorder overhead is noticeable. Real game timing, file growth and Windows UI behaviour still need a live test.

## Version 0.6.10

The native identity test covers 529 aliases, 300,000 temporary addresses, repeated roster changes, inactive-to-active transitions, cookie changes and a context reset. The disk guard fixture checks launch, ongoing capture, stopping without restarting and room for the copy. The plugin passed the PE and loader emulation checks. Run tests/identity_cache_test.cpp and tests/disk_guard_test.cpp with a C++17 compiler.

The Rust test anonymous_appearance_requires_exact_native_pair checks the match and rejects changed sample keys. The full Soulfly recording at tick 99595 was unavailable for replay. On Windows, check the IDs after an extended session and try the Damage numbers toggle on an existing run. A live game test and a low-space test on a real Windows volume are outstanding.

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

## Studio and plugin 0.6.6

The release suite passed 87 tests. Nine additional library tests with asset fixtures and one integration test with the 130916 recording also passed. Formatting and Clippy checks passed. The Windows x86 plugin and x64 helper and Studio were cross-compiled. Loader emulation, six launch scenarios, PE checks and the C++ recording fixture passed. These checks use simulated game or OS calls. Live performance and capture on Windows still require testing.

The recording rebuilt with all 12 embedded scenes intact. The decompressed gameplay and RNG SHA-256 digests matched the original. All 301 new image entries passed digest checks. The original input had 69,291 verified random draws. Rebuilding uses the active mod assets only to generate display information.

- The projectile that appears at tick 1317 used 18 distinct tiles over 18 observed ticks. Its old recording has an inferred phase in a verified 21-frame cycle. A separate test checks that logged child counters override the estimate.
- Rotation changes for the same rolling actor at ticks 2500 through 2504. The wrapper is mirrored. The artwork pivot comes from the display-list transforms.
- The dig prompt uses the fourth glyph, with mirrored versions of the five prompt poses. The code checks the placement assignment and button selector in the supplied player movie. The end-to-end check covers the left-facing character.
- The three scorpions use all 110 requested poses. The Corn Boss uses 435 of 436 requested poses. One dig pose had no rendered pixels and could not be verified. Ten player spawn poses involved an unavailable helmet. Two lobby backgrounds and one animal type remain unsupported.
- The old recording contained no explosion events. Optional ground previews yielded 60 nonempty preview frames in level14 and 2,235 in level69, counting simultaneous effects separately. There were no changes to captured entity positions or event counts. New event playback was checked using mod assets and fixture data for a nested hit, a large blast, an impact flash and a shockwave. This does not establish coverage of every modded effect.

To repeat the mod-specific tests, point `CT_TROLL_DATA` at the corresponding data directory and `CT_TROLL_REPLAY` at the rebuilt test file. Run `cargo test --release --lib troll_rotation -- --ignored` and `cargo test --release --test modded_playback -- --ignored`. The public archives omit game data and user recordings.

## Studio and plugin 0.6.5

- The Rust release suite passed 86 tests. Four additional tests with supplied vanilla assets passed, including the check that an unset flag matches frame 1 while frame 2 produces a different image. Formatting and Clippy checks passed. Optional tests have their own fixture requirements.
- The C++ fixture passed with direct named enemy parts, the nested escape prompt, trails and explosions. The compiled x86 DLL passed loader emulation with the supplied loader, six simulated artwork launch paths and the artifact checks covering 28 guard regions. The native worker mock passed. These tests use stubbed OS calls.
- The earlier six-scene modded recording retained both decompressed stream hashes and mapped all 3,554 active actor samples. There were 157 estimated poses and 176 blank samples. The optional lobby background had a truncated SWF field and was skipped. All 65 embedded image hashes matched. The raw capture remains unchanged.
- Two synthetic examples use invented positions and inputs. The 120-tick actor example with matching vanilla data mapped all 420 samples, including two scorpions, two antlion rigs, a flag change, a throw and a level 7 boss. The nine joystick tiles on the waiting pose are distinct. The 120-tick effects example mapped all 620 samples including 44 trail variants, 25 player bomb poses and 21 other explosion poses. Four trail poses are fully transparent. Offscreen Studio checks showed the trail and explosions at tick 34. Both rebuilt examples retained the hashes of their original gameplay and RNG streams. All 18 actor image hashes and 16 effect image hashes were verified.
- The Windows files were cross-compiled. Live gameplay, timing, network input visibility and normal exit on Windows still require local testing. The drag-and-drop shortcut calls the tested Studio auto-art command but was not executed under Windows. Pose counts include transparent or inferred frames and do not measure visual accuracy. Old logs cannot supply effects they never recorded.

## Historical results

## Studio and plugin 0.6.3

The 32-bit plugin and 64-bit Windows Studio and helper were cross-compiled. The release check compares Windows file and product versions, original filenames, file descriptions, application title and exact helper name. The compiled DLL passed loader emulation with the supplied cc-plugins loader, mock launch and shutdown checks and PE verification. Live Windows gameplay, performance and the share of projectiles captured in a real run still require testing.

### Compression checks

| Recording | Bytes | Default sharing parts |
|---|---:|---:|
| Supplied vanilla raw | 140,231,405 | 8 |
| Compact raw | 48,165,673 | 3 |
| Previous full artwork copy | 252,056,993 | 14 |
| Compact copy with identical artwork | 159,979,488 | 9 |
| Compact copy with regenerated actor poses | 160,437,561 | 9 |

- The older vanilla session had 2,667,094 starts and zero gameplay snapshots in context 3. Context 10 had 82,440 starts and 82,439 completed ticks. Studio removed 2,662,401 auxiliary starts and 5,324,802 redundant RNG boundaries across eligible contexts. Index rows fell from 2,753,988 to 94,257. Checkpoints can still create rows between sampled markers.
- A separate streaming comparison verified 1,705,934 retained event records, including all gameplay starts, snapshots and inputs, and 630,395 RNG records including every draw, call, checkpoint and gameplay boundary. It excluded auxiliary markers, accounted for sequence renumbering and checked the new session header separately. The compact copy preserved all 113,728,208 logical artwork bytes before actor regeneration.
- Both compact variants have identical logical gameplay and RNG streams. Studio retained 1,177,157 entity samples, 164,878 input states, 184,937 verified RNG draws, 185,030 random calls and 2,809 checkpoint continuity comparisons. Inspection reported a clean close and no RNG warnings. The original game input, map and actor data were left intact.
- The rebuilt version preserved all 29 scene descriptions, geometry and level image hashes. It contains 14,387 animation entries. The nine sharing parts are at most 19,000,000 bytes each. Their rejoined SHA-256 is `130ae3d34a9615c46d6002a5aa6453c0568253eb4c91fe99248dcfa5c62997b5`, equal to the input.
- These are measurements of compacting an existing session. New run sizes depend on activity and the amount of recorded FX. The helper can embed additional frames. The compact file discards redundant diagnostic timestamps and is unsuitable when those timestamps are required.

### Projectile and animation checks

- The synthetic VM fixture exercises arrow-like samples, stale item names, an inactive shadow, a detached body, numeric pickup reuse, direct magic spawns, explicit rotation and inner playheads. World and RNG tests cover the bounds and auxiliary sampling decisions.
- Local FX tests rendered 11 of 11 requested poses with matching counters from each of the supplied base and mod movies. The vanilla example used against a different FX timeline produced no matches, as intended. The examples inside the public archives contain synthetic coordinates and no game art.
- The separate synthetic artwork recording has 120 ticks, 448 shot observations and 13 embedded poses. Offscreen Studio rendering at tick 12 showed four concurrent sprites at their own positions. It demonstrates the viewer with synthetic data. A new game capture is required to verify the DLL on real arrows, magic and enemy attacks.
- The supplied player movie confirms that a walking shield can retain a stopped blank laser clip. The test compared the resting and explicitly triggered versions. The two images differ only when a trigger is selected in the test. The real recording at tick 3303 displayed the Corn Boss, UID 49, and shielding without a spurious flash. The rebuilt `stand` pose for UID 49 was nonblank at all 225 observed standing samples.
- The two `walkthru` players at tick 17722 have individual animation sets and a 12-image estimated grounded cycle. A separate test verified direct inner counters, repeated seeks and a change of child frame. For the two-player cannon sequence, the updated artwork supplied a nonblank image at all 66 observed samples of UID 1018 and all 68 of UID 1019. Visual agreement with every game frame remains unverified.
- The existing level renderer is unchanged. No claim of a full fix is made for environmental props, doors, rocks, relics, transformations, arbitrary enemy animations, underground poses, character-specific attachments, or ant-lion head visibility. The renderer cannot infer script-driven visibility from an empty authored image alone.
- 80 ordinary Rust tests passed. Additional local tests exercised actor motion, the shield, projectiles, pickups, animals and two offscreen UI recordings. Rust formatting, Clippy with warnings denied and 20 Python checks passed.

### Windows acceptance test

1. Keep a single versioned plugin/helper pair in the game's `plugins` folder. Open `examples/synthetic-projectiles.cctlog` first to check the viewer toggle without a game. The public example deliberately uses markers.
2. Launch a fresh game. Fire arrows both ways, try a magic projectile, and include an enemy shot and a pickup. Walk while shielding. For two players, enter a doorway together.
3. Quit normally. Keep the same data files installed until the helper writes a report. Check **Session** in the new `-art.cctlog` for projectile samples, sprite poses and incomplete scans.
4. Step through the release and impact. Inspect ground `x,y`, `body_offset_y`, speed, effect and body frame, direction and owner where known. A slot may switch between a shot and a pickup. **Follow slot** should follow that reuse. Missing artwork should show a marker. Rewind and check the same ticks.
5. For an unexpected result, preserve the original log and artwork report. Record the tick, actor ID, level and the active FX file version. Use `auxiliary_ticks=1` or `projectiles=0` for separate diagnostic comparisons if needed.

## Studio 0.6.2 artwork and long recordings

The Windows x64 Studio and artwork helper were cross-compiled. The 32-bit `actor-motion-1` DLL is byte-identical to 0.6.0. The tests below used the native offline reader, automatic helper and offscreen interface. Live Windows launch, GPU behaviour and game timing still need confirmation.

- The automatic `--finish` path processed the 140,231,405-byte vanilla recording with matching data. The 252,056,993-byte result retained the compressed gameplay and RNG frames byte for byte. Index summaries matched except for the new artwork. All 184,937 RNG draws verified. On this host the automatic helper took about 35 seconds and peaked at 52,840 KiB resident memory. These are local measurements.
- The old conversion held 1,764 animation entries and matched 148,528 of 369,933 active actor samples. The new one holds 14,219 entries and matches 369,196 samples. The counts include 43,022 blank samples and 2,343 outer poses with frozen child clips. There were 737 fallback samples. Lobby art and seven humanoid appearances were unresolved. The 29 scenes, 266 sprite rules and 84 animation sets rely on 746 images. The 572 motion sheets alone exceed the previous decoded session allowance. This counts matched artwork and cannot certify visual fidelity to game footage.
- A second pass starting with the previous animated copy kept its backgrounds and reached the same frame count and sample coverage. The modded regression mapped 53,813 of 53,813 samples with 2,858 entries, including 1,728 samples whose nested timing was estimated.
- A separate check against the entity records and final manifest reproduced the active, matched and blank counts. For a death flash, ID 97 in context 10 has body frames 18, 19, 20 at ticks 4,871–4,873. The middle frame is blank. The level 53 painting slot ID 2314 switches from blank to a visible picture and back.
- Splitting into 14 parts at 19,000,000 bytes and rejoining reproduced the complete file. The offscreen Studio worker opened both the single file and part five with all siblings present. It visited all nine contexts, including the actor-free context with 2,667,094 ticks. Each run exercised 262 different textures and selected 900 animated frames, including backtracking. At each tested position all required layer, sprite and sheet handles were present.
- 76 routine Rust tests passed in the default build and 55 with the graphical interface disabled. Additional local tests passed for the animal and drop selectors and modded player and beetle timelines. Regressions cover a 65 MiB aggregate PNG payload, 40,000 valid tiles, 70,000 different requests, cache eviction and conflicting alias fingerprints. For large-session tests set `CT_LARGE_SESSION` to the local file or a part, then run `cargo test --locked --release --bin castle-telemetry-studio large_recording_timeline_and_worker -- --ignored --nocapture`.

## Studio 0.6.1 large recording fix

This patch changes only the viewer and command-line reader. Both files under `plugins` are byte-identical to 0.6.0. The updated Windows x64 viewer was cross-compiled. The offline tests used native builds of the reader and the offscreen Studio interface. A live Windows launch was not tested here.

- The 0.6.0 reader rejected a 140,231,405-byte recording at the tick index check. A separate reference build with only the two count thresholds raised indexed 2,753,988 ticks across nine contexts, 4,377,483 gameplay records and 5,973,491 RNG records. Of the ticks, 82,440 were in the gameplay context and 2,667,094 in a context with no actors.
- The updated reader matched the reference summary, a digest of every tick's timestamps, context, number, actor count, scene, scene ID and flags, and 73 detailed seeks including raw records, expanded properties and reconstructed RNG states. Checks included repeated jumps, reverse order, the old two-million boundary and the end of the file. RNG checks verified 184,937 draws. An earlier recording containing embedded animations also matched.
- In one local optimized reader comparison, peak resident memory during indexing and seeks went from 1,484,744 KiB in the reference to 322,208 KiB. Time to ready was 32.4 and 18.8 seconds respectively. Measurements vary by hardware, system load and log contents. They exclude the Windows rendering backend.
- Offscreen GUI checks opened the file, selected the gameplay context, visited all nine contexts and sought to the beginning, middle and end. The recording also opened from part five of eight. Joining all parts at the default 19,000,000-byte limit reproduced the original byte for byte.
- 71 regular Rust tests passed with the GUI and 51 in the CLI-only configuration. An additional streaming stress test generated 2,000,001 ticks and 10,000,006 combined records without game files. Tests cover fragmented ranges, interleaved contexts, sparse and late ticks, RNG-only rows, current-tick metadata, large logical offsets and resource limits.
- Run `cargo test --locked --release --no-default-features --test large_index -- --ignored` to repeat the generated stress test.

## Studio 0.6.0 and actor-motion-1

These historical checks cover the 0.6.0 build. The Windows executables were cross-compiled. A live Windows run with this build, including the new unnamed child readings and their performance impact, is still required.

- 66 Rust tests passed with the viewer enabled and 46 with the CLI only. Formatting and Clippy passed. Local asset tests also exercised the 257-frame player, 25-frame beetle, old sprite identifiers, 29 animal variants, 43 drops and 10 levels.
- Seven host C++ tests, 21 Python checks and 18 emulated getter cases passed. Startup, loader, RNG and normal exit probes used the compiled DLL. A synthetic clip fixture checks unnamed-child selection and rejection.
- One supplied mod recording contained 53,813 active player and enemy samples. All resolved to a pose, including 52,073 with a recorded body frame, 12 with a root-only pose and 1,728 estimated from an unnamed child. The 2,858 pose requests shared 1,758 distinct images across 21 sheets. There were 242 samples with empty artwork. The map and three levels matched, with 139 BSP segments. A truncated SWF field prevented the lobby background from loading.
- A 240-tick offscreen playback check covered an airborne player and a level-specific boss. A second conversion from a static artwork copy gave the same sample coverage. The new recording exported the original gameplay and RNG bytes. With the default part limit it split into two parts that rejoined byte for byte.
- See [Height and animations](ANIMATION.md) for a manual test. Secondary scripted motion, unobserved effects, estimation and other mods still need comparison with gameplay footage. The coverage counts describe this particular recording.

## Studio 0.5.0 and actor-fields-1

These historical checks apply to 0.5.0.

- 60 Rust tests passed with the viewer enabled. The CLI-only configuration passed 42 of these. Formatting and Clippy passed. The keyboard tests exercised tap, hold, reverse, release and text focus. An offscreen UI run placed the scene bar and full-width slider on the same span.
- Two simultaneous prey groups, independent Chasers, non-chasing and skipped actors, invalid and stale references and a boss with incomplete evidence were tested with synthetic samples. The real targeting branches were read from the supplied vanilla MAIN and level scripts. See [ATTRIBUTES.md](ATTRIBUTES.md).
- Seven host C++ test programs and 21 Python checks passed. A separate executable probe exercised 18 getter cases with synthetic clip memory under x86 emulation. Startup, profile rejection, RNG and exit tests used the compiled 32-bit DLL. The Windows executables were cross-compiled.
- The C++ fixture emitted actor changes that Studio opened across a slot handover, including a deleted field, a zero-valued mod property, reference-valued prey, arrays, weapon and draw observations. A separate artificial 600-tick workload used 30 actors with 200 fields each and four changing fields per actor. Its 93,378-byte result excludes a full game's other events and artwork. It cannot be used as an estimate for real runs.
- The local vanilla artwork test resolved all 29 animal frames and the 43 selected drops. The scene regression resolved 10 images, 372 line segments and 61 waypoints. Two older captures retained the original gameplay and RNG streams on export. An older Crusades recording was also reprocessed with troll art and its two streams compared byte for byte. No older run can supply missing 0.5 telemetry.

### Local acceptance check

1. Open the synthetic attribute example and check the tick 3 values in ATTRIBUTES.md. Advance and reverse through the UID change. Pin each targeting checkbox separately and then all three together.
2. Start the game with the updated pair. Visit a level with multiple enemies and an animal. Collect a drop and use magic. Exit normally. Open the new ready copy and check Session for a matching build, actor field counts, partial snapshots, queue drops or faults.
3. Compare facing, the two frame counters, origin, animal and pickup positions to video. Inspect an enemy's prey, priority and role together. In co-op check that ranks are separate per player. A boss may have its own targeting rules. For the level 56 fight compare the visual weapon with the last stats ID, tick and raw bonuses.
4. For a mod, search for a known custom property and then open a separate vanilla capture to check that the extra name disappears. Compare frame pacing and size with the optional INI settings if needed.

Live process launch, game speed, coverage of uncommon enemies and mods, exact sprite registration and the real-time Windows artwork handoff still require a fresh run on the supported Windows game. Do not treat these offline tests as certification of a submitted run.

## Studio 0.4.0 and actor-art-1

The Windows plugin and both 64-bit Rust applications were cross-compiled.
Testing combined host builds of the Rust code, software-rendered egui views,
the native writer with simulated Win32 I/O and emulation of compiled x86 code.
Launching Steam, the game and the two Windows EXEs together remains untested.

| Scene PAK stem | Static frame | Authored segments | Waypoints |
|---|---:|---:|---:|
| level14 | 3 | 45 | 0 |
| level40 | 3 | 8 | 6 |
| level56 | 3 | 23 | 5 |
| level58 | 3 | 114 | 8 |
| level86 | 3 | 21 | 7 |
| c_level5 | 1 | 28 | 13 |
| soulflylevel8 | 1 | 94 | 18 |
| soulflylevel30 | 1 | 39 | 4 |
| map | 1 | — | — |
| mapsoulfly | 1 | — | — |

- The Rust parser and renderer produced ten images. Independent comparison with
  the JPEXS-based extraction found identical segment types, endpoints within
  0.0001 world units and matching coordinates for all 61 waypoints. This checks
  the authored segments against another importer. Live collision preprocessing
  and pixel alignment with a real game's camera remain unverified.
- A synthetic normal-close test used a folder with spaces, nested mod folders,
  loaded scene events and known PAK digests. Starting the companion independently
  produced a 7,181,288-byte copy with 10 scenes, 372 lines and 61 waypoints.
  The synthetic preview labelled as such used a different stop record and manual
  processing. It split into four parts under a 1,800,000-byte cap and reassembled
  byte for byte. No PAK or personal recording ships with the public software.
- Both December 6 and December 10 recordings were processed offline. Their
  original gameplay and RNG frames matched byte for byte. The December 6 file
  required manual import and matched four assets by name. The December 10 close
  record was accepted by the helper. Only the map was available from that run.
  Legacy RNG warnings and missing camera information remain visible.
- A changed candidate was skipped while another scene remained in the output.
  Different same-name files required a disambiguating digest or folder. Tests
  covered identical duplicates, repeated visits, case differences, missing and
  corrupt inputs, unsupported paths, empty logs, non-normal stops and refusing
  to overwrite an existing copy.
- The 50 default Rust tests, 36 CLI-only tests, 21 Python tests, formatting
  and Clippy with warnings denied passed. The optional local scene test and
  egui mesh export also ran. UI checks included real recorded enemies on a
  Soulfly level, slot selection, whole-level fitting, map art and missing camera
  handling. No timing benchmark for a live game has been made.
- The x86 build passed the supplied loader emulation, startup profile checks
  at two bases, 32 shutdown cases and six RNG cases. A separate test of the
  compiled launch routine used six stubbed Win32 scenarios including startup
  failure and handle cleanup. A C++ mock verified the source's path selection,
  changes to cached digests, argument quoting and optional helper detection.
  These tests use stubs and do not establish actual Windows scheduling or
  process creation.

## Character and weapon checks

The December 11 recording from the preceding build closed normally. The
supplied standalone player PAK is byte-identical to the one in the Crusades
ZIP. Decoding the replacement MAIN PAK reproduced the supplied quality-of-life
SWF exactly. The two replacement world maps differ from those recorded.

- An independent chronological scan of 19,052 active actor samples checked
  the generated rules. It found 16,779 player-family matches, 333 War Machine
  samples, 1,716 Barbarian Boss samples and 224 samples from 23 unresolved
  troll lives. The mod ZIP did not include the inherited etroll.pak.
  No sample matched more than one rule.
- The verified player PAK has body symbol 252 on stand and 1161 on
  beefy_stand. The ordinary pose uses 73 for the belt, 99 for the shield,
  140 for the helmet and 251 for the weapon. The program discovers them by
  labels, instance names and callbacks each time. These IDs are not constants
  in the renderer. The beefy pose has no weapon selector.
- 42 ordinary outfits used 20 distinct weapon IDs. Seven beefy outfits were
  rendered. In a separate controlled render, swapping weapon 6 for 64
  changed the knight PNG. Swapping 14 for 33 left the beefy PNG identical.
- At context 10, tick 1500, Studio showed the player, skeletons and beefy
  enemies. At tick 3590, the War Machine and Barbarian Boss were both
  visible. These checks used Studio's real egui output rendered in software.
- The manual upgrade retained the four original scene layers, 114 BSP
  lines, 31 waypoints and both decoded telemetry streams exactly. The viewer
  verified 18,203 RNG draws. The output split into five parts with a
  1,800,000-byte limit and reassembled byte for byte.
- The companion was run separately with a reconstructed raw capture.
  The replacement maps were skipped because the hashes differed.
  Restoring the ZIP's maps gave the same 55 image digests as the upgrade.
  The compressed gameplay and RNG frame prefix was byte-identical.
- A synthetic player, ally, enemy and boss fixture exercised the new metadata,
  shared artwork, appearance changes and absent duplicate snapshots.
  A changed player fingerprint triggered the verified MAIN portrait fallback.
  The recording had no active NPC allies, so a real ally is still unverified.
- The C++ equality test checks status, string content and identity changes
  while ignoring padding. Actual size and timing gains need a fresh run.

## Earlier validation

## Studio 0.2.2 for Windows

The Rust suite passed 33 tests. The separate UI mesh exporter was exercised
with a previous recording, a synthetic handover and a session containing all
three test levels. Clippy with warnings denied and the formatting check passed.

- Using context 10 from the earlier recording, enemy slot 1 shows UID 17 at
  tick 935 with 3951 / 4000 HP. UID 40 is the next occupant at tick 1024 with
  4000 / 4000 HP. The comparison reads the same values from the indexed log.
  At tick 1024 the table lists all 13 active enemies even where labels would overlap.
- Headless tests click overlapping HP labels, pin a coordinate, select a table
  row and switch follow modes. The synthetic demo exercises previous, first
  and next navigation in both directions, missing ticks, the same-value filter,
  fractional HP, zero HP, slot reuse and separate player/enemy slots.
- Missing or anonymous IDs remain distinct. A test checks the previous
  occupant's final entity sample, its historical appearance and context
  separation. The comparison never writes into the selected tick.
- The December 10 gameplay and RNG pair round-trips byte-for-byte through
  conversion, three sharing parts, reassembly and extraction. The converted
  file is 380,037 bytes for 4,653,951 gameplay bytes and 1,884,224 RNG bytes.
- The three test PAKs were imported again using the packaged Python helper.
  Its two unit tests cover short SWF lengths and the outer export transform.
  For level 14 the frame origin corrected the left boundary to -472.45.
  The three layer extents agree with the exported frame transforms to within
  0.05 world units. The pack was tested with each of its eight manifests.
- The combined test session contains 3 unique PNGs, including one larger
  than 1 MiB. The viewer now reads large assets in chunks and handles a
  renderer limit of 2048 pixels while retaining original PNGs in the log.
  All three image byte sequences survived embedding. The combined file was
  split into three parts and reconstructed byte-for-byte.

The Windows executable is cross-compiled. The renderer tests exercised the
actual UI with a software test harness. Native Windows launch, GPU presentation,
live gameplay, player/ally inputs, multiplayer coverage and backdrop alignment
still require local testing. The included DLL is byte-identical to 0.2.1.

## Studio 0.2.1 and entities-input-2

The 0.2.0 plugin wrote a session header and 53 startup checkpoints in the
reported empty recording. Its executable hash check passed. Its runtime matcher
rejected any region longer than 256 bytes. Two declared input regions are 978
and 737 bytes long, so the matcher could never enable capture.

The corrected worker compares each region in chunks. The startup and shutdown
test calls the compiled matcher on the supplied executable image at two load
addresses. All 28 regions pass on each intact image. Deliberate mismatches in
each later chunk of both long regions fail with the corresponding region name.
Restoring the bytes makes the same check pass again. The test uses the
independently unpacked text section and emulated Windows/CRT services.

Opening the reported recording in 0.2.1 gives its startup diagnosis. A fresh
Windows session is still required to verify live tick, input and ally capture.

## Studio 0.2.0 / entities-input-1 additions

- 28 guarded native regions, 3,568 bytes. The new DLL builds as PE32/i386 with unchanged plugin exports and no network dependencies.
- Input reader: 2,112 comparisons against actual native input dispatch/axis/binding instructions on synthetic memory pass. Compiled Key dispatcher hooks preserve true/false results and ABI at both executable bases in the RNG harness. Device answers/rebinding are fixtures; this is not a multiplayer test.
- Metadata written on change is resolved by context/UID/tick. Tests exercise backwards scrubbing, changing appearance, separate identities and mixed true/false query results.
- Scene-visit construction and scene-jump controls are tested. A regression test checks identical world-canvas rectangles during pending and completed tick loads.
- Embedded PNG deduplication, split/rejoin and stream-byte preservation are tested. Both PDAG byte orders and truncated geometry are tested. Real supplied example extraction found 51 authored lines and three waypoints; its native PDAG has 67 segments and three waypoints. This difference is expected after BSP preprocessing.
- The preceding real December 10 capture still converts/extracts/splits/joins byte-exactly under this reader.
- The user reported the preceding build working. No new input/ally capture or playable base-game artwork was attached. The new DLL, live input semantics, remote-player coverage, real skin mapping and real level-image alignment require local acceptance tests.
- Windows/Linux executables are cross-built/built respectively. Native egui headless tests cover the UI, including static PNG rendering. Full desktop/GPU launch tests remain unavailable here.

The remainder records the preceding compression/camera milestone and its measurements.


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

- Live **actor-art-1** execution, especially input/ally capture and performance in busy scenes. The previous build supplied a complete recording. A fresh 0.4 capture is needed to verify names, meter-only targets and data volume on Windows.
- Camera properties in every modified PAK, or exact visual agreement during rotation, shake, zoom transitions or interpolation. The rectangle represents logical script bounds, not pixel-perfect rendering.
- A real Windows desktop launch of Studio or a native Linux display session in this environment. Linux command-line execution and native egui headless rendering/interaction were tested. Native display creation was unavailable in the sandbox. GPU drivers, desktop dialogs and high-DPI behavior need user testing.
- Windows MSVC builds, broad distro compatibility, very long/large-session performance and multi-player edge cases. The provided Windows executable is a GNU-LLVM cross-build.
- Authenticity, cheat detection, complete observation of every game subsystem, or external writes/alternate RNG generators. Consistency checks cannot establish those claims.

## Local acceptance test

1. Close the game and keep a backup of the previous DLL. Update both files from the Windows ZIP’s `plugins` folder. Keep the existing loader and ping fix. Leave Studio closed.
2. Visit the world map and a level. Change weapon, take a sandwich, allow an enemy slot to be reused, meet a boss or NPC ally when possible and quit normally.
3. Check for the original under `telemetry-logs` and a paired `-art.cctlog` and `-art.txt` in `ready`. Verify the report against the mod you used. Open the artwork copy in Studio. Inspect Session for closure and warning/counter data.
4. Click an actor and compare its pose, equipment and exact HP to video. Inspect the weapon field before, during and after a beefy transformation. Check paired damage calls and per-tick RNG. Confirm actual camera values in `camera_state` and compare the dotted rectangle with video.
5. Click **Fit level**, check collision overlays, drag the view, re-centre, scrub backward/forward, change context, and toggle display fields. No recording should change.
6. Set a small temporary split limit (for example 100,000 bytes), split, open a part with all siblings present, then temporarily move one part aside and confirm a missing-part error. Restore it. Restore the default of 20 MiB (20,971,520 bytes).
7. For byte-level regression on an old recording, run `python tools/check_roundtrip.py --studio PATH_TO_STUDIO PATH_TO_OLD.jsonl`. This preserves originals and tests conversion, extraction and sharing parts in a temporary folder.

If the game fails to start, remove only the new telemetry DLL and retry. Retain any `.cctlog` diagnostics. If camera data is missing, report the camera flags/property statuses and the scene/mod name; guessed offsets or fallback camera sizes are deliberately not used.

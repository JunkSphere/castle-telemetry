# Local test and diagnosis

## Windows acceptance for 0.6.14

1. Remove previous telemetry binaries. Install the versioned DLL and its matching helper. Retain the existing loader and ping fix. Verify the INI enables `hitboxes=1`.
2. Make a short Normal run, then an Insane run. Open each new recording and inspect the toolbar over playable ticks. The original log remains readable if you remove both optional artwork packs. If difficulty stays unknown, inspect the typed `tick_end.insane_mode` cell and report the scene, build, and tick.
3. In the supplied vanilla build try punch100_3 on grounded and jumping targets. Freeze playback and click an attack box. Compare both the recorded call inputs and the actual HP change. A blocked air check need not prevent juggle motion. Check at least one unrelated mod with vanilla rule comparison disabled.
4. Set a theme and a key, export the profile, restart, and import it. Test held left and right arrows and art-list navigation. Write an analysis and check that an unavailable variable gives a gap, whereas false plots as zero.
5. Compare the same tick on full, linked and restored copies. Keep all split parts together. Without the appropriate packs, a linked log should identify missing artwork. Compare camera, actor poses, text, damage and RNG when reopening after restoration.


## Windows acceptance for 0.6.13

1. Keep the previous build outside the game while testing. Start with the default settings, one plugin DLL and its matching artwork helper. Play offline. Do a menu transition, open the lobby, play a level, collect a coin, swap a weapon, defeat an enemy and open a chest. Exit normally. Confirm a new log under `telemetry-logs` and its artwork copy under `ready`. No stop file is required.
2. Open the artwork copy in Studio. Check the camera, HUD, sky and foreground toggles independently. Pause during an attack. Use **Display → Attack hitboxes** and change **Overlays** line, fill, colour and spacing. Missing collision events should not leave lingering boxes. Try a level30 geyser if available. Some native or level-specific checks are unsupported.
3. For the Painter, compare the brush's colour before and after a paint stroke, the vanishing paint and the visible death clip. Inspect the actor's display tree. For pickups and FX, check `visual_tree` in the tick data, including a spinning outgoing weapon and a coin. Rewind through the same frame to confirm the pose. Verify the weapon keeps its UID at landing if the recorded item checkout and body are unchanged.
4. Compare **Analysis → Item drops** over a single tick, the scene and the whole context. Check that a carried item appears only in the overlapping range view. Review `drop_origin` before treating a source as known. Check partial sample warnings. Confirm HUD copies do not create new world pickups where the vanilla path is known.
5. Test `paranoid=1` separately on a short offline recording. Inspect the Session tab, code inventory, dispatch and property events and coverage flags. Use `export-code` with an empty destination path. Review personal data and code before sending a sample. Restore `paranoid=0` for normal recording.
6. Test recovery on a truncated copy, leaving the original intact. Wait for the writer and the game to close first. Verify the recovered log opens through the last complete tick and clearly reports the interruption. Exact crash time and unsaved bytes cannot be recovered.

## Windows acceptance for 0.6.6

1. Install the matching DLL and helper, keep the mod installed and close the game normally after the run. Open the new artwork copy. The companion report should include a projectile animation count for a run with nested projectile movies.
2. Try a player bomb against the floor and a normal projectile against a wall. Check **Session** for measured explosion and impact samples. In **Display**, turn each category off and back on. A ground hit can open a different FX slot with a different UID.
3. In a mod with custom sprites, check the roll pivot on two consecutive ticks, seek backwards, then replay at normal speed. The selected pose should repeat on the same tick. Check the digging prompt facing both ways.
4. If an effect is absent, inspect the raw session, the helper report and the flags on the tick. The recorder retains its configured world time budget. A missing sample might reflect an exhausted budget, an untracked clip outside the FX list or an effect that exists for less than a game tick.
5. For performance comparisons, set `other_fx=0` for a second run and compare tick duration, recording size and missed world snapshots. The existing timing budget is unchanged.

## Other checks

1. Use a single matching DLL and helper pair. Open `examples/synthetic-effects.cctlog` in Studio, choose **Auto artwork…**, select the vanilla data directory and save a new file. At tick 34 toggle the trail and explosions separately. The main shot should remain.
2. In game, use a boomerang, detonate a bomb and trigger magic. Include a burial by the level 7 boss or a level with scorpions and antlions. Exit through the game menu and wait for the artwork report before changing game data.
3. In the new `-art.cctlog`, check **Session** and **Inputs**. Search **Display** for `boomerang` and `magic timer`. Check the trail, throw, flags and animated joystick while the player waits. Check facing and sway on the same ticks after stepping backwards.
4. If something is missing, check whether the original log contains `boomerang_trail`, `explosion`, `prompt_frame` or `body_parts`. If absent, check the INI and warnings. For present records check the helper report, artwork switches and the game data revision. Note the context, tick, enemy UID and report.

## Projectile acceptance

1. Keep a single versioned plugin/helper pair in the game's `plugins` folder. Open `examples/synthetic-projectiles.cctlog` first to check the viewer toggle without a game. The public example deliberately uses markers.
2. Launch a fresh game. Fire arrows both ways, try a magic projectile, and include an enemy shot and a pickup. Walk while shielding. For two players, enter a doorway together.
3. Quit normally. Keep the same data files installed until the helper writes a report. Check **Session** in the new `-art.cctlog` for projectile samples, sprite poses and incomplete scans.
4. Step through the release and impact. Inspect ground `x,y`, `body_offset_y`, speed, effect and body frame, direction and owner where known. A slot may switch between a shot and a pickup. **Follow slot** should follow that reuse. Missing artwork should show a marker. Rewind and check the same ticks.
5. For an unexpected result, preserve the original log and artwork report. Record the tick, actor ID, level and the active FX file version. Use `auxiliary_ticks=1` or `projectiles=0` for separate diagnostic comparisons if needed.

## Minimal acceptance capture

Use the exact hashed executable and any intended PAK set whose property/function names match the INI. Built-in defaults work without an INI. Capture approximately a minute in a populated level: move in both directions, take damage, hit several enemies, kill one, trigger another spawn, then pause and resume. Finish by quitting the game normally. There is no STOP-file step; old STOP files are ignored.

```powershell
$latest = Get-ChildItem 'C:\Program Files (x86)\Steam\steamapps\common\CastleCrashers\telemetry-logs\*.cctlog' | Sort-Object LastWriteTime -Descending | Select-Object -First 1
$destination = Join-Path $env:TEMP ("castle-telemetry-" + [guid]::NewGuid())
.\castle-telemetry-studio-v0.6.9.exe inspect $latest.FullName
.\castle-telemetry-studio-v0.6.9.exe extract $latest.FullName -o $destination
Get-Content -LiteralPath (Join-Path $destination 'session.jsonl') -Tail 1
```

Run the commands above from the extracted Windows package. The last line of the exported JSONL should have `event:"stopped"`, `stop_reason:"normal_process_exit"`, and `process_exit_code` (normally 0). Also inspect errors/drops. See [NORMAL_EXIT.md](NORMAL_EXIT.md) if completion is missing. Inspect the log with `python tools\validate_log.py FILE.jsonl --require-milestone`. Exit 0 means its requested structural/milestone conditions were found; inspect warnings as well. Exit 1 is structural failure or disabled installation, and exit 2 is absent milestone evidence. It does not certify correct gameplay or a complete run.

With the RNG build, also visit `map`, `mapsoulfly` (for the supplied mod), and a playable level. Inspect `scene_state.scene` and `tick_end.scene`; they should show the actual asset basename, with separate `scene_status` loading/loaded/unknown. See SCENE_STATE.md for the prior callable-tag bug and raw evidence.

Keep both matching `.jsonl` and `.rng` files. Run `python tools\rng_log.py FILE.rng --require-complete`, then `python tools\rng_log.py FILE.rng --calls` to inspect actual arguments/results. Full-state queries and expected limits are in RNG.md. A valid clean run should have no RNG drops/read faults/concurrency/descriptor/file errors. A record with `tick:null` is explicitly unscoped, not a missing event silently assigned to gameplay.

Expected observations:
1. `hooks_installed`, followed by context/tick records. Name indexing can take several seconds.
2. Player entity `x`/`y` change with movement; `health` corresponds to the game. Inactive players can be present; inspect `active` and `alive`.
3. Enemy entity records contain readable `x`, `y`, `health` and nonzero UIDs. Compare `slot`, raw object and allocation cookie during respawns. Test reuse of the same pool object, including inactive state carried to a later life.
4. `call_enter` named `f_Damage`, argc 6, with the target object and five other typed inputs; matching `call_exit` by call ID. An undefined return is expected on early exits. Match the target's object/UID against entity snapshots.
5. `tick_end.flags` settles to zero during ordinary gameplay. Missing unused player slots are normal. Stats should show no drops, faults, thread skips or context overflow.

The validator reports cadence per context and maximum snapshot cost. Prefer the context with the actual `loader.game.game` entities; UI/loading contexts can also emit root-dispatch ticks. Use a video/time measurement over sustained unpaused gameplay. Repeat at different render limits (for example 60 and 144 fps if supported): the gameplay tick rate should remain about 30 Hz. Check pauses separately. A contrary measurement is a failed tick-boundary hypothesis, not evidence to divide the reported tick counter by a guessed factor. Return the log for analysis of the native boundary.

Compare CPU/frame timings for otherwise similar runs with and without the DLL. To isolate RNG overhead, compare two DLL runs with `rng_enabled=1` and `rng_enabled=0` under `[telemetry]` in the optional `plugins\castle-telemetry.ini`; restart between runs. This switch does not disable existing entity/damage capture. Leaving `trace_functions` empty also reduces selected AS tracing, although the automatic identity/scene functions remain observed. `snapshot_qpc` measures only entity-snapshot work, not all callback cost. Do not use a debug breakpoint session for performance measurements. Check complete health/coordinate records after loading and level transitions. Avoid drawing run-verification conclusions from this POC.

## Optional load/proxy check before the game

```powershell
.\bin\proxy_smoke.exe --plugin (Resolve-Path .\plugins\castle-telemetry-v0.6.9.dll).Path
.\bin\proxy_smoke.exe (Resolve-Path .\bin\dinput8.dll).Path
```

The first command loads the plugin, invokes `plugin_init` twice with the observed 12-byte context, prints its return codes (both should be zero), then invokes `plugin_deinit`. The second calls the real Windows DirectInput8Create through the proxy and prints its HRESULT; it should return a DirectInput object. In either case the telemetry worker should log `disabled` with a hash mismatch because the host is the smoke program, not Castle Crashers. That is the expected profile rejection. Its diagnostic log is in `telemetry-logs` beside `proxy_smoke.exe`, because that is the host executable in this test. The smoke binary is compiled but has not been executed in this environment. Run the commands separately. Do not run it from a game directory with unrelated proxy DLLs.

## Startup-only diagnostic

The fixed build works with its built-in defaults, so first try replacing only the plugin DLL. A new log should have `build:"auto-stop-1"` and `entry_mode:"cc_plugins"`. Startup checkpoints are flushed individually before hashing, profile checks, queue allocation, hook creation/enabling and observer activation. `exit_hook_enable_ok` confirms that automatic stopping is armed. Send the newest JSONL and `cc-plugins.log` if startup still fails. A final checkpoint identifies the reached stage, not necessarily the faulty instruction.

To isolate loading/hash/profile checks from hook installation, close the game and set `diagnostic_only=1` under `[telemetry]` in `plugins\castle-telemetry.ini`. If no INI exists, create a text file with exactly:

```ini
[telemetry]
diagnostic_only=1
```

Launch normally. Successful checks end with `diagnostic_complete` and `hooks_installed:false`; no game hooks are installed and no gameplay data is recorded. Set `diagnostic_only=0` (or remove that newly created INI) before testing normal capture. This option differs from `diagnostic_properties`, which needs the gameplay hooks.

## Failure guide

| Observation | Investigation |
| --- | --- |
| No log at all | Verify the existing loader loads `plugins/castle-telemetry-v0.6.9.dll` (inspect `cc-plugins.log`), or that the standalone proxy is beside the launched EXE. Confirm INI `enabled=1`. Check `telemetry-logs` beside the EXE; it must be writable by the account running the game. Run the smoke tool. A loader/CRT failure occurs before the worker can log. `OutputDebugString` reports output-directory/open failures. |
| `executable_sha256_mismatch_or_unreadable` | Compare the logged actual SHA with README; game updates and unpacked/patched EXEs need new analysis. Renaming is harmless. Do not disable the check. |
| `runtime_profile_timeout_or_stop` | Confirm normal game launch and compare the named code block in profile.json. Another mod may already have hooked the code; packed code may not have unpacked. Wait threshold is 120 s. STOP files are ignored. |
| No final `stopped` after normal quit | Check build `auto-stop-1` and startup `exit_hook_enable_ok`. Keep both files and describe how you closed the game. The three-second limit, an active callback, disk error or a different exit path can prevent a complete tail. See NORMAL_EXIT.md. |
| RNG companion missing | Check session `rng_enabled`, `diagnostic_only`, `disabled` and startup stage. A setup/file error stops capture. The RNG file shares the JSONL basename; it is not JSON text. |
| RNG gaps/mismatches | Keep both files and the reader output. Drops, concurrent RNG, an unsupported descriptor, direct state writes or a lost tail require diagnosis. Do not treat reconstructed state across a reported gap as complete. |
| MinHook error | Preserve exact reason and build. The hook installer fails without enabling telemetry when a target cannot be prepared. Do not force a target address. |
| Context/ticks but no entities | Wait for indexing. Check `tick_end` world/path flags. Confirm modified MAIN uses the same names. Try the short diagnostic mode below. |
| No ticks, but calls with `tick:null` | Calls are outside the observed node/root wrapper, or that profile's boundary isn't being reached. Send the log, especially `unscoped_advances`. Do not synthesize ticks from render events. |
| Missing properties | A property may be absent, a built-in getter, an accessor or from a different object. Use the property diagnostic. Missing values are never converted to zero. |
| No f_Damage despite combat | Confirm exact function/alias name in the scripts or briefly enable `trace_all`. Check skipped-call counts and queue drops. Other object classes can dispatch elsewhere. |
| UID 0 or identity flag | Cache limit/read failure; inspect diagnostics. Restart for a bounded first experiment. Long-run ID reuse requires additional lifecycle work. |
| Snapshot flags 8/16 | Enemy cap or time budget reached. Increase only as needed in INI and measure overhead. Max supported enemies is 512, properties 16, players 16. |
| Dropped records | Writer cannot keep up or queue contention occurred. Shorten captures, reduce traced functions/properties/entities, use a faster local disk. Logs with losses cannot establish complete execution. |
| Read faults/thread skips | Preserve context/tick/call data and stop the capture. Memory layout/context lifetime/thread ownership assumptions need examination. |
| Immediate exit with old build | The supplied loader unloads DLLs without `plugin_init`. Replace only the telemetry plugin with this fixed build; see LOADER_FIX.md. |
| Crash with fixed build | Remove the telemetry DLL after exiting, preserve the newest partial log, cc-plugins.log and any crash dump. Include exact EXE/DLL hashes and INI. Test startup-only mode above if needed. Use shipped map/debug information to symbolize observer addresses; game addresses need its module base. |

## Short diagnostic mode

Set `diagnostic_properties=1` for one short run. It emits up to 128 dictionary entries and 128 child names for each context's root, first observed player and first observed enemy. This reveals actual interned names/types and available paths without invoking game getters. It can exceed the ordinary snapshot budget during the dump. Set it back to 0 afterward.

If function names are unknown, additionally set `trace_all=1`, initially keeping `call_budget=128`. Calls beyond the budget are counted. Increase temporarily only if necessary. Keep diagnostic logs short: every typed value adds output volume. There is no network upload and no file-size rotation in this minimal implementation; the capture normally lasts until game exit. The optional `CastleTelemetry_Stop` export still allows a developer to request an earlier stop.

To continue the investigation, provide both matching JSONL and RNG files (or JSON excerpts plus the complete RNG companion), INI, exact EXE/DLL hashes, render setting, and actions performed. No game asset edits are required.

For advanced inspection, load the process in a 32-bit-aware debugger and examine `base+0x11b2e0` at entry: ECX is receiver, stack slots are documented in RESEARCH.md. Inspect the 16-byte result at the caller after return. Existing detours mean the first instruction may be a jump to the observer. Avoid modifying game memory during inspection. A debugger stop changes timing, so use it only to inspect ABI and state.

## Reproduce the native instruction tests from a local dump

This optional route avoids distributing or requiring an unpacker. In a separate launch **without the telemetry DLL or other code hooks**, pause the game after normal startup in a debugger. Find the loaded executable base with `lm`. In WinDbg, substitute the actual numeric start/end addresses for base plus the following RVAs:

```text
.writemem C:\Temp\cc-text.bin (base+0x1000) (base+0x1a50a3)
```

The last address is inclusive; expected file size is `0x1a40a4`, the .text virtual size. Use actual addresses in the command rather than the word `base`. This writes a separate diagnostic file, not game memory or assets. Resume/close the game after the dump; this debugger session is not a performance test.

```powershell
python -m pip install pefile unicorn
python tools\normalize_text_dump.py --exe C:\Game\castle.exe --dump C:\Temp\cc-text.bin --runtime-base 0xREPLACE --output C:\Temp\cc-text-preferred.bin
python tools\emulate_native.py --exe C:\Game\castle.exe --text C:\Temp\cc-text-preferred.bin
```

The normalizer reverses HIGHLOW relocations in the dump only, making code addresses consistent with the preferred-base PE data used by the emulator. It refuses to overwrite the input files. Runtime patches or an incorrect dump cause the emulation checks to fail; do not treat a patched dump as baseline evidence. These optional Windows debugger instructions have not been executed here.

## Initial descriptor warning

The first live RNG test passed output/state comparisons and clean stop, but rng-state-1 marked three initial descriptor reads as mismatches. Native construction seeds before publishing the pointer. rng-state-2 records that exact case as informational `rng_initialization_observations` (normally 3); unexpected missing descriptors still warn. Existing captures are not rewritten. See RNG_LIVE_CAPTURE.md for evidence and remaining limits.

# Castle Telemetry 1.0.0 for Windows (in development)

[Full feature list](FEATURES.md) · [Changelog](CHANGELOG.md)

Castle Telemetry aims to record each Castle Crashers play session exactly as it happened. Studio reconstructs gameplay tick by tick from recorded states and events. It doesn’t simulate missing player actions. If visual details are missing, Studio may use fallback artwork or draw objects in a different order. When you start playback partway through a song, Studio waits for the next recorded music cue by default.

## Features

- **Recording** — Record gameplay at 30 simulation ticks per second. Choose Log for detailed analysis, Demo for playback with event timestamps or Reduced Demo for smaller files.
- **Playback** — Timeline, scene selection, single-tick stepping, reverse playback and adjustable speed.
- **Display** — Level artwork, character animations, projectiles, effects, camera bounds, BSP lines, waypoints and hitboxes.
- **Inspection** — Tracking by entity ID or slot, changes within a tick, live values and graphs.
- **Analysis** — Damage, DPS, healing, Overjuggle, critical hits, item drops, weapon stats, AI roles, slot inheritance and RNG coherence. Custom analysis scripts.
- **Resource packs** — Mod detection, sprite previews and optional sound playback.
- **File tools** — Artwork loading, interrupted log recovery, selection export, compact copies and file splitting.
- **Settings** — Recorder INI editor, keyboard shortcuts, colours, overlay styles, layout and shareable profiles.
- **Updates** — Manual checks and optional checks when Studio or Castle Crashers starts. Downloads require approval.

## Installing on Windows

1. Close Castle Crashers, Studio and the artwork helper. Run `castle-telemetry-setup.exe` from the [release](https://github.com/JunkSphere/castle-telemetry/releases). This single installer includes Studio, the official packs and the optional game components. You can watch recordings without installing the game.
2. Choose from 14 languages and regional variants, including British and American English, Spanish (Spain and Latin America), Portuguese (Portugal and Brazil), French, German, Italian, Russian, Japanese, Korean and Chinese (Simplified and Traditional). Studio starts in the same language. Change it later in **Settings → Appearance → Language**. **Default** restores the installation language. Code, filenames and recorded values keep their original spelling.
3. Review the Studio folder, shortcuts, update checks and playback choices. Setup adds Studio to Windows Search and offers to open Castle Telemetry recordings by default. The desktop shortcut and both startup update checks are optional.
4. **Studio and game recorder** is selected by default. Choose the folder containing `castle.exe`. Setup creates `plugins` for the recorder and `CastleTelemetry` for the artwork helper. It adds `dinput8.dll` only if missing. Choose **Studio only** to leave the game folder untouched.
5. Leave **Log** selected for detailed analysis. Choose **Demo** for smaller playback files with event timestamps, or **Reduced Demo** to save more space by omitting some timestamps. You can change this later in **File → Recording settings (INI)**.
6. Review the recording, resource pack and artwork cache folders. Choose **Install**. After playing, exit the game normally and use **Open recording** in Studio to select your `.cctlog` or `.cctdemo`. Studio can stay closed while you play.

**Adding recording later** — Close Studio and the game. Run the installer matching your current Studio version and choose **Add the recorder and helper (resets the recorder INI)**. Select the folder containing `castle.exe`. Studio keeps its settings and recording folder. Save a copy of any customised recorder INI first.

**Opening recordings from Windows** — Leave **Open recordings in Studio** selected. Double-click a log (`.cctlog`), Demo (`.cctdemo`) or any split part (`.cctpart`). Keep all parts together. Setup keeps your choice through updates and repairs. If Windows already opens a recording in another app, select **Open Windows default app settings** on the last setup screen, or open **Settings → Apps → Default apps** and choose Castle Telemetry Studio for that extension.

**Moving from 0.8** resets all Studio preferences, including shortcuts, colours and folder choices. Installing the recorder also resets its INI. Save a copy of any settings you want to refer to later. Setup leaves recordings, custom packs and existing cached artwork where they are. Choose their existing folders to reuse them.

On Windows, Studio tries OpenGL 2.0 or newer at startup and retries once with Direct3D 12 if OpenGL fails. To start with Direct3D 12, run the Studio EXE with `--direct3d`.

### Where files go

Setup suggests separate, writable folders on a local drive. You can change them before installing. Avoid symbolic links and junctions.

| Contents | Default location | Purpose |
| --- | --- | --- |
| Studio | `%LOCALAPPDATA%\Programs\Castle Telemetry Studio` | The program, notices and uninstaller for your Windows account |
| Resource packs | `resource_packs` under the Studio folder | Graphics, sounds and analysis data for Vanilla and supported mods |
| Recordings with the recorder | `CastleCrashers\telemetry-logs` | Original gameplay files to keep, back up or share |
| Recordings for playback only | `Documents\Castle Telemetry\telemetry-logs` | First folder Studio browses for recordings |
| Artwork cache | `%LOCALAPPDATA%\CastleTelemetryStudio\artwork-cache` | Reusable local artwork that can be regenerated |

The usual Steam game folder is `C:\Program Files (x86)\Steam\steamapps\common\CastleCrashers`. If Steam uses another library, use its **Browse local files** command to find `castle.exe`. Setup uses your Windows account and needs write access to the selected folders.

From 0.9.4, Setup installs `castle-telemetry-studio.exe` in the Studio folder. With recording enabled it places `castle-telemetry.dll` and `castle-telemetry.ini` in `CastleCrashers\plugins` and `castle-telemetry-art.exe` in `CastleCrashers\CastleTelemetry`. The optional cc-plugins loader goes beside `castle.exe`. The portable ZIP keeps version numbers in its filenames.

Setup checks the names and SHA-256 hashes of old recorder and helper files. A test build can have the same filename as a release and a different hash. If an unrecognised recorder blocks installation, move the file named in the warning out of `plugins` and keep it for inspection. Leave the INI, loader and unrelated plugins in place.

### Repair and uninstall

For a missing official pack, use [Check for updates](#windows-updates) in Studio. To repair the installation, close Studio, the game and the helper. Run `castle-telemetry-setup.exe` for your current Studio version. Choose **Repair this installation**, or **Update this installation** if you last ran Setup for an earlier version. Both preserve your settings.

Close Studio, the game and the artwork helper. Choose **Uninstall Studio** in Setup or remove **Castle Telemetry Studio** in Windows Settings → Apps. To remove an earlier version with the new recording controls, run the latest installer and choose **Uninstall Studio**.

Setup removes Studio, its managed resource packs, settings and caches, the recorder and the artwork helper. It removes the recorder INI if Setup created it. It removes its own unchanged loader when no other plugins remain. It keeps pre-existing or shared loaders, custom files and other mods. Older releases did not track ownership of the loader, so an earlier loader can remain.

**Recordings are kept by default.** To permanently remove them, check the folder shown in the dialog and tick **Also delete recordings and remove the folder if empty**. Choose **Uninstall Studio**, then hold **Hold to delete recordings** for two seconds. You can also focus that button and hold Space. Release early or move off the button to stop the countdown. Cancel to leave the recordings in place.

This removes recognised .cctlog, .cctdemo and .cctpart files directly in the displayed folder. Setup removes the dedicated `telemetry-logs` folder once it is empty. Other files, subfolders and custom folder roots stay in place. Silent uninstall always keeps recordings.

## Opening recordings

**Analysis → Overjuggle** is the new name for **Damage at 0 HP**. The report and its custom analysis preset still use the same calculations. The **At 0 HP** total excludes the finishing hit.

Double-clicking another recording in File Explorer opens a tab in the running Studio window. Return to the previous tab to continue where you left off.

Each file dialog remembers its own last successful folder. **Save compressed copy** starts in your configured recording folder. Browsing elsewhere and cancelling leaves your previous choice in place.

**Open recording** shows session start and end in UTC. An ≈ marks an estimate from the original filename and recording clock. Unknown times remain blank or show a dash. Studio lists recordings in the chosen folder newest first and groups matching original and artwork files. **Open original** skips the cache and the artwork prompt. You can keep this view open alongside the same recording with artwork in another tab. Use **File Explorer** to browse elsewhere. Studio estimates the mod from the file fingerprints and installed resource packs, then checks it when you open the recording.

**Older recordings** can show a compatibility note. **Legacy** includes older JSONL logs and artwork copies with a matching original. **Limited** means you can open the log but some capture information is missing. **Unsupported** means this version cannot read the format. Select **Review file…** to see why. Checking compatibility leaves the files in place. On Windows, if **Delete…** is available, moving the selected file to the Recycle Bin requires a second confirmation. Choose **Keep file** to retain it. Keep all split parts together.

Use **+** to open another recording in a tab. Switching tabs pauses playback. Use **Ctrl+Tab** to switch tabs, **Ctrl+Shift+Tab** to go back and **Ctrl+W** to close the active tab. Close tabs you no longer need to release their memory.

Each loading tab shows the filename and explains the current step. You can switch tabs or select **Cancel** to stop that load. Cancelling artwork preparation leaves the recording open.

## Loading artwork

Open the original gameplay log. By default, Studio automatically uses valid local artwork when you reopen it. If there is no valid cache entry, Studio normally asks **Cache artwork now?**

- **Cache artwork now** prepares artwork from installed playback packs. It adds **0 bytes** to your log.
- **Continue without artwork** opens the gameplay data. You can add artwork later.
- **Open artwork copy** appears only when Studio finds a matching older `-art.cctlog`, including copies in `telemetry-logs\with-artwork`. Studio opens that copy only when you select it.

You can switch tabs while Studio indexes a recording or prepares its artwork.

### Missing artwork

**If some PAKs differ**, Studio lists the changed files and can offer **Use pack artwork anyway**. For example, item restocks can change `map.pak` while a killbind changes `main.pak`. The pictures can differ from your session. Studio requires at least one matching recorded hash, a unique closest set of packs and a file for each recorded PAK. For missing files or an ambiguous match, check the original game folder.

Choosing this option caches an **Art preview** locally for this recording and pack set. When you reopen the log, Studio prefers verified artwork and can reuse the preview if needed. The preview leaves the original recording unchanged. Studio keeps any scripts already recorded in the Log. It skips scripts from substitute packs, hides unverified level guides and leaves preview artwork out of exports. To share an exact copy, use **Check game files…** or **File → Auto artwork** with the matching game files.

1. Choose **File → Auto artwork** to try your installed packs. If you already see **Check game files**, continue to the next step.
2. If the packs cannot supply the artwork, choose the `CastleCrashers\data` folder used for this session. Select **Check PAK hashes**. Checking files leaves the recording unchanged.
3. Review the SHA-256 results. Studio blocks the copy if hashes disagree or a file with a recorded hash is missing. Older logs may allow a match by name alone. Check that the game and mod versions are right before accepting those matches.
4. Choose a new filename and select **Use this folder and build copy**. Studio rechecks the files, opens the new copy and leaves the original untouched. Where possible it links resources already in your packs and adds only the missing ones. Check the results for skipped artwork.

After a crash, wait for the game to close and choose **File → Recover log** before loading artwork. Studio saves a separate copy up to the last recoverable tick. It can then load artwork for that copy. Artwork cannot restore missing events or placements.

## Recording preferences and storage

In **Settings → Recordings**, choose whether to **Reopen the previous recording when Studio starts**. You can also choose when to prepare and load artwork.

- **Use cached artwork when opening recordings** is on by default. Studio loads valid local artwork automatically.
- **Ask to cache artwork when none is available** is on by default. Studio prompts you when you open an uncached log.
- **Cache artwork when the game closes** is off by default. Enable it in Setup or later in Studio with the matching recorder and helper installed.

With caching on exit enabled, the helper prepares artwork even when Studio is closed. It runs only if the game exits normally and the recording finishes successfully. It uses the packs in the configured resource pack folder. It leaves the original log unchanged and creates no separate artwork copy. If the packs can’t supply the artwork, open the log in Studio and follow the usual prompt.

Studio and the helper share a **512 MiB** cache. When enabling caching on exit, accept the suggested location or select **Choose folder…**, then **Use this folder and enable**. Studio keeps old cache files in their original location. You can see the path and open the active folder in **Settings → Recordings**. The default is `%LOCALAPPDATA%\CastleTelemetryStudio\artwork-cache`. Entries expire after **30 days**. Pause playback and wait for file operations to finish before clearing files. Release the button or move away before two seconds to cancel.

- Hold **Clear artwork cache** for two seconds to free space. Open tabs, recordings and installed packs stay intact. You can cache the artwork again next time.
- **Clear telemetry logs…** permanently deletes **every file and subfolder** under the selected `telemetry-logs` folder, including artwork copies and unrelated files. The folder itself stays in place. Back up anything you want to keep, close Castle Crashers, check the displayed path and counts, tick **I confirm Castle Crashers is closed**, then hold **Permanently clear telemetry logs** for two seconds. This cannot be undone.

## Recording settings

Open **File → Recording settings (INI)** in Studio. You can do this without opening a log. Check the path at the top. If necessary, choose the Castle Crashers game folder to load its installed INI or create one beside the recorder.

- **Log** (`.cctlog`) is the default. It keeps random number draws, detailed actor data and the order of property changes within each tick. Choose it for analysis or to export either type of Demo later.
- **Demo** (`.cctdemo`) keeps combat events, selected actor values and the individual timestamps of the events it records. It skips random number draws and the sequence of property changes within a tick.
- **Reduced Demo** (`.cctdemo`) saves more space by omitting some timestamps for drawing updates, function calls, camera samples and player names. It keeps tick timing, input, sound and actor timestamps, and call durations. Choose it for playback if you won’t need the exact time of each event.

**Both Demo modes are a work in progress.** Some characters, animations or effects may be missing or look wrong. Choose a preset, review its changes, then select **Apply to draft** and **Save INI**. The recorder reads your settings the next time the game starts.

- **Standard rules** lists the available settings. Search by description or INI key. To stop logging, untick **Enable recording** and select **Save INI**. This leaves previous recordings alone.
- **Custom rules** lets you select properties from the vanilla reference or the current recording. You can also type names used by a mod. For example, add `wander_timer` to `properties` or `f_EnemyWalk` to `trace_functions`. Keep the default position and health fields. You can select up to 24 properties and 16 functions. Automatic discovery already looks for direct actor fields outside the list.
- **INI preview** shows the file that Studio will write. **Default INI** shows the original, commented example and lets you copy it. Expand **Differences from defaults** to compare any changed values.

**MAIN and level scripts since 0.9.7** — With the matching recorder and helper, a new **Log** can save one gameplay block per version of MAIN and each visited level, including modified PAKs. Open **Session → SWF code** below **Contexts** to see the original frames and any capture gaps. MAIN normally uses frame 2. Levels usually use frame 1, though some mods use frame 2. **AS calls** shows functions observed on a selected tick.

Select **Export SWF code…** and choose a destination. In the new `SWF-code` folder, open `index.json` and find the movie’s `gameplay_doaction` filename. The `.bin` file contains the original bytecode. You can also run `.\castle-telemetry-studio.exe export-code "run.cctlog" -o "run-code"` from the Studio folder with a new output folder.

For older Logs with missing code, try **File → Auto artwork** with the exact game files used for the recording. A preview pack cannot restore missing mod code.

Click the recording type beside the viewer tabs to open **Session**. If an actor scan timed out, Studio shows the first affected context and tick. New installations allow 4 ms per scan (`snapshot_budget_us=4000`).

**Export → Save compressed copy…** saves a complete Log (`.cctlog`) or Demo (`.cctdemo`) under a new filename. A Log stays a Log. The copy preserves every gameplay record in order, including exact timings and combat events. It also keeps all recorded RNG draws and embedded artwork. You can open any part of a complete split set and save it as one compressed recording.

**Sharing recordings** — Use **Studio 0.9.7 or newer** to inspect recorded scripts or open copies with newly linked artwork. Standard compression and Demos require at least Studio 0.9.2. Logs saved with maximum compression can require Studio 0.9.9 even if you later save a standard compressed copy. Pack-linked copies with the new Frost King teleport frames require at least Studio 0.9.5. Keep the original if you need its file hash or support for an older viewer.

The recorder compresses Demo drawings and timestamps in small blocks while you play. After recording, Studio can compare longer stretches of either a Log or a Demo. It tries different ways to store repeated movements, timestamps and events and keeps the smaller result for each group. An already compressed file may stay the same size. You still need matching resource packs for any artwork the file references.

**Export → Save with maximum compression…** can shrink a complete Log or an exported Log selection. Studio preserves all recorded data and checks that the original streams can be restored exactly. Allow extra time and memory for large Logs. **Use Studio 0.9.9 or newer to open the copy.** Keep the original for anyone using an older version.

In the 1.0.0 preview, **Export → Save with linked code…** works with complete Logs that contain recorded scripts. Studio uses maximum compression and keeps the linked copy only if it is smaller than the ordinary compressed copy. For a clip, choose **Export selection → Save with linked code…**.

Choose an installed pack under **Mod** for Analysis and optional linked exports. Studio remembers your choice locally for Logs with the same set of movie names and PAK fingerprints, regardless of row order or duplicates. It ignores the choice if the pack is missing. **Auto-detect mod** forgets it. **Embedded MAIN** and **Recorded only** create no new links.

Studio checks MAIN and level scripts against mod and Vanilla playback packs. It keeps the full block unless it can verify that a reference or patch saves space and restores the exact script.

Use Studio 1.0.0 or newer for mod links and 0.9.9 or newer for Vanilla links. Recipients without the matching playback packs can still play the Log but cannot read the linked scripts. To avoid adding links, choose **Save with maximum compression…** or **Save selection**. Keep the original Log. Linked copies can still contain private mod code.

From the command line, use `compress run.cctlog --link-code --max-compression -o run-linked.cctlog`. Omit `--max-compression` for standard compression. For a clip, use `export-selection run.cctlog 2 100 500 --link-code -o clip.cctlog` with your context and tick range. For either command, use `--link-code --mod "Troll Mod 5.1.2"` with the exact installed label, or omit `--mod` for automatic detection.

For Demo exports, `save-demo --max-compression` tries stronger lossless compression. Use `save-demo --compact-timing` to export a Reduced Demo. Both options are off by default.

Studio may rebuild cached artwork for the copy on first open. **Compact copy** is a separate tool that can remove timing records or replace embedded art with pack references.

To share a Log, choose **Export → Save as Demo…** or **Save as Reduced Demo…**. For a clip, choose **Export selection**, set both ends and choose either Demo option. Studio keeps the original Log. You cannot recover omitted timestamps or turn either Demo back into a Log.

Use **Save as** to create a separate INI file. The plugin reads `CastleCrashers\plugins\castle-telemetry.ini` when the game starts. Changes affect future recordings. The **Display** checklist only changes playback.

### Disable recording in the INI

To disable recording, close the game and set `enabled=0` in the `[telemetry]` section of `CastleCrashers\plugins\castle-telemetry.ini`. If there is no INI, create it beside the DLL with just these lines.

```ini
[telemetry]
enabled=0
```

Set `enabled=1` to record again on the next launch. This does not change existing recordings or the optional game startup check.

## Controls

In the **Sounds** panel, select a sound and use **Up** or **Down** to preview neighbouring sounds while paused. Untick a sound to mute it during playback. **All** changes every sound in the filtered list. Clear the search and filters first to change the whole list.

Enable **Sound playback** and **Match speed and pitch** to play music and effects at the timeline speed. Slow playback lowers the pitch and fast playback raises it. This option is off by default. Previews always play at 1×. Sound preferences are saved automatically.

**Fit camera** follows and clips to the recorded camera. Empty margins preserve the aspect ratio. Drag or zoom to return to free movement.

In **Display → Guides → Entity labels**, choose **Show all**, **Hide all** or tick individual categories. To see only player labels, choose **Hide all** and tick **Players**. You can also click a label and untick **Show labels for all** for its category. These choices leave sprites and health bars unchanged.

Expand **Splash magic** or another display category to show or hide individual recorded types. Turning the category off and back on selects every type.

Under **Display → Label and table values**, expand **Targeting** and tick **Current prey**. When the recorded reference matches a player on that tick, Studio shows their name and slot. **Inspect** retains the raw prey reference and shows the signed `body_y` reading separately from **Visual height**.

In **Display → Guides**, tick **Camera bounds** or **Attack hitboxes** to show them. Turn off **Gameplay only** to see your selected overlays.

Expand **Guides → Entity labels** or **Combat and effects** to choose individual types for the whole recording. A count in brackets shows the number of distinct recorded instances of that type. You can hide the text independently of the artwork. In **Inspect**, untick **Show this placement** to hide a single tracked instance or **Show all** followed by the type name to hide every instance of that type. Restoring the type keeps individually hidden placements hidden.

**Attack hitboxes** (**H**) includes a depth range when Studio can verify it. A separate **Hurtbox targets** cross marks a defender’s ground position. New recordings can show the position at the check. In older logs a uniquely matched sample from the same tick is marked **Target · tick sample**. A cross has no implied size.

Choose **Enabled only** or **Disabled only** to take a snapshot of the matching checkboxes. This works in Art, Sounds, Raw fields and the Display and Inspect field lists. Tick or untick rows without losing your place. Click the current filter to refresh or **Show all** to clear the checkbox filter. Your search stays in place. **Up** and **Down** move in the most recently selected list.

In **Art → HUD → Screen**, untick **Player name tags** to hide all level-start names, shadows and arrows, or click a name or arrow and untick its player row. **Display → Guides → Entity labels** controls Studio’s own labels separately.

In **Art → HUD → Screen**, click the visible item wheel in the scene to select it. Untick its row to hide that wheel or untick **Item wheels** to hide them all. For pause menus, use **Art → HUD → Pause menu**. If an older recording contains no pause frames, you’ll need a new recording with the updated plugin.

Select **Hitbox targets** to find the previous or next tick with an attack check. An area describes where a check occurred. It does not prove that the target took damage. When a Refracted geyser check lacks the target’s range, Studio draws only the recorded width.

In **Settings → Shortcuts**, tick **Show Studio in Windows Search**. Search for **Castle Telemetry Studio** from Start. The shortcut keeps your selected theme’s helmet colours when Studio closes and points to the new version after an in-app update. Untick it to remove the shortcut.

Drag the edge or corner of the settings window to resize it.

In any open dropdown, use **Up** and **Down** to browse. The list scrolls to keep the highlight visible. Press **Enter** to select the highlighted option or **Escape** to dismiss the list. Your selection in the list behind the dropdown stays in place.

Use **Default** beside a setting to restore just that value. Choose Dark, Light or a named palette in **Settings → Appearance → Presets**. This list stays open after you choose a preset so you can try several in a row. Changing a colour adds **(modified)** to the preset name. **Revert** beside a colour restores that colour from the selected preset. **Revert** beside the preset and **Reset colours** both restore all eight colours and clear the marker. Click outside the list or press **Escape** to keep the last selection and close the list.

**Intelligent randomise** can generate light or dark palettes from any preset. It checks text contrast against panels, windows, buttons and selected rows. Timeline labels adapt to each segment. **Reset colours** restores the starting preset. Studio asks Windows to refresh the taskbar icon and the icons for registered .cctlog, .cctdemo and .cctpart files when you change the accent or panel colour. This leaves your default app choices unchanged.

Use **Undo** in Settings or press **Ctrl+Z** to reverse up to 48 recent Studio settings changes, including colour and shortcut edits. The history lasts until Studio closes. It cannot restore deleted files or change a saved recorder INI.

Recording rules have their own controls in the INI editor. Save the INI to apply changes on the next launch.

Fresh installations show camera bounds and health bars over gameplay, with **Player inputs** above Positions. A repair preserves your current display settings.

If the recorder reports a capture flag, select **Inspect details** on the timeline. This pauses playback and explains the selected tick. A missing gameplay world is normal during loading and on menu screens. Dropped frames measure playback separately.

Starting or resuming mid-song waits for the next recorded music cue by default. To replay the active loop from its beginning instead, enable **Restart music mid-level** in **Sounds**. The recording has no exact audio position. Use **Sounds → Go to music start** to play from the original cue. With **Match speed and pitch** off, music and effects are muted above 1×.

Above the Positions view, **Gameplay only** hides Studio annotations while keeping the game's HUD and the same camera framing. Turn it off to see your chosen annotations again. In **Settings → Shortcuts**, you can assign keys for gameplay only, all labels or individual label categories.

When you upgrade from 0.9.5, Studio changes the default **F11** shortcut to **G** if that key is free. It keeps custom shortcuts and leaves cleared shortcuts unassigned.

| Action | Default control |
| --- | --- |
| Play or pause | Space |
| Toggle full screen for Studio | G |
| Toggle full screen playback | F |
| Leave full screen playback or Studio full screen | Esc |
| Step back or forward | Left or Right |
| Play backwards or forwards | Hold Left or Right |
| Pan or zoom | Drag or scroll |
| Inspect an entity | Select its label |
| Select a scene | Scene visit |

**Display** controls visibility. **Inspect** shows the selected entity. **Analysis** starts on **Entire recording** and remembers **Tick range** or **Current scene** across reports in the same tab. **Sounds** includes optional playback. **Settings** contains key bindings and colour schemes.

## Recorded display and overlays

The item wheel and HUD counters use values captured from the game’s text fields on that tick. Missing readings leave those counters blank. Some menu labels can use English text from the matching resources. You can check inventory and other internal attributes in **Inspect**. The optional **HP telemetry overlay** shows internal health separately.

**Overlays** opens on **Camera bounds**. Choose another style, such as **Melee**, to edit it. Adjust its colours, line pattern and fill using the preview. Select another style to keep editing, or click outside the menu to close it.

## Artwork controls

In **Positions → Art library → Art**, choose **Level** for scenery and skies or **HUD** for the game interface, screen filters and the pointing hand. A click selects artwork in the current tab. Double-click to select the frontmost visible piece across both tabs. Shift-click selects a shape inside a sprite. Right-click a row and tick **Disable all of this type** to hide every copy. Untick it to restore just the copies that were visible.

**Gameplay only** keeps the view in place. Use **Display → Guides → Entity labels** to show or hide labels by category. **Height guides** draw over the other overlays when enabled. **Off-screen arrows** start off and can be enabled under **Guides**. This leaves the game’s own pointing hand alone. Untick **Display → Guides → Entity circles** to hide the black dots at ground level. To hide the white selection circle, untick **Display → Guides → Position markers**.

**Art → HUD → Pause menu** lists symbols from a matching pack even for older recordings. To replay the actual in-game menus, make a new recording with **Menus and HUD** enabled (`screens=1`) under **File → Recording settings (INI)**.

## Sharing

- If Studio loaded all the artwork from packs, share the original gameplay log with anyone who has those same packs.
- If Studio built a copy using game files, share that copy. Recipients need any packs listed under **Resource packs**.
- To include the linked artwork in the file, open the recording with its required packs installed and choose **Resource packs → Save self-contained copy**. Sound playback still uses the regular packs.

**Export selection** saves a tick range. In **Export → Split for sharing**, type or paste the maximum size per part in MiB. Studio accepts decimals such as `19.5` and previews the part count. The default is **20 MiB** (20,971,520 bytes) per part, including its 128-byte header. Updates and repairs preserve your custom limit in bytes. The command-line `split --limit` option also takes bytes. Keep all parts together and open any one of them. Studio 0.9.7 and later accept identical copies. If two copies disagree, place one complete set from a trusted source in a fresh folder and open a part there.

For older recordings with embedded artwork, **Resource packs → Save smaller copy** can replace matching resources with links to the listed packs. Keep the full recording.

Recordings can include player names, text and private mod code. Check the mod author’s permissions before sharing. Even a short Log selection can include entire scripts. Demo and Reduced Demo omit the new capture records, but embedded artwork can still contain scripts.

## Windows updates

In **Check for updates**, you can independently enable checks when Studio or Castle Crashers starts. Both are off by default. Checks request public release information from [GitHub](https://github.com/JunkSphere/castle-telemetry/releases/latest). They send no recordings, player names, local paths or preferences.

**Windows launch issue** — [An unconfirmed report](https://github.com/JunkSphere/castle-telemetry/issues/2) describes Castle Crashers exiting before any prompt when Studio is open and an update is available. If this happens, try opening **Resource packs → Check for updates** in Studio and unticking **Check when Castle Crashers starts** before launching the game again.

When the Studio startup check is enabled, hover over **Studio updates** to see progress or the result. A tick means you are up to date. Select **!** to review a failed check and retry. Available updates open for review.

**Upgrading from 0.9.0–0.9.3** — Close Castle Crashers and the artwork helper. Choose **Download and run Setup** to move to the latest stable version. Studio verifies the installer before opening it. Choose **Update this installation** to keep your settings and recordings. If you use the recorder, leave **Update game plugins** ticked for this upgrade so that Setup can move both game components to their new filenames.

**Starting with Studio 0.9.4**, both installed and portable copies update directly in Studio. Choose **Check for updates** to compare your files with the latest release and restore missing official packs, even on the current version.

1. Review the file list and download size. Leave **Update game plugins** ticked for script capture and automatic helper shutdown. Untick it to keep your current recorder and helper.
2. Close Castle Crashers, finish any file operations and choose **Download and install**. Studio requests only the changed or missing files and checks their SHA-256 hashes. If the server ignores partial requests, Studio downloads and verifies the full ZIP.
3. Choose **Restart Studio** to use the updated files. Your INI, loader, other plugins, custom packs and recordings stay in place.

Studio backs up the files it replaces so it can roll back a failed update. Tick **Keep backups after updating** before installing to keep those copies in `telemetry-update-backups` for manual recovery.

If the game is closed and an update is waiting, check for a **Castle Telemetry updates** window. The helper can also be preparing cached artwork. From 0.9.7, Studio asks matching automatic helpers to stop and waits up to ten seconds for them to exit. Manual artwork jobs can finish normally. If the warning remains, check the named process ID in **Task Manager → Details**, then retry after it exits.

When upgrading from 0.9.4–0.9.6, check for a **Castle Telemetry updates** window and let any artwork jobs finish. If Castle Crashers is closed and an older artwork helper is stuck, you may need to end that helper once in **Task Manager → Details** and retry.

The optional game startup check uses the helper even if Studio is closed or recording is disabled. If it finds an update and verifies your Studio executable, it can offer to close the game normally and open Studio for review. **Unsaved progress may be lost.** Choose **No** to keep playing. Choosing **Yes** still leaves the download and installation for you to approve. If the helper cannot verify Studio, use **Check for updates** in Studio.

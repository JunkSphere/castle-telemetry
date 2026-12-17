# Castle Telemetry

**[Download Castle Telemetry for Windows](https://github.com/JunkSphere/castle-telemetry/releases/latest/download/castle-telemetry-windows.zip)** · [All releases](https://github.com/JunkSphere/castle-telemetry/releases) · [Changelog](CHANGELOG.md) · [Full feature list](FEATURES.md) · [Installation and controls](START_HERE.md) · [Build from source](BUILDING.md)

Castle Telemetry aims to record each Castle Crashers play session exactly as it happened. Studio reconstructs gameplay tick by tick from recorded states and events. It doesn’t simulate missing player actions. If visual details are missing, Studio may use fallback artwork or draw objects in a different order. When you start playback partway through a song, Studio waits for the next recorded music cue by default.

**[What’s new in 0.8.2](CHANGELOG.md#082)** · Navigate dropdowns with the arrow keys and Enter. Long values keep their precision without shifting the layout. The Frost King now appears in Crusades 2.1 recordings.

## Features

- **Recording** — Local gameplay logs at 30 simulation ticks per second. Player names, inputs, entity attributes, ActionScript calls and RNG state.
- **Playback** — Timeline, scene selection, single-tick stepping, reverse playback and adjustable speed.
- **Display** — Level artwork, character animations, projectiles, effects, camera bounds, BSP lines, waypoints and hitboxes.
- **Inspection** — Tracking by entity ID or slot, changes within a tick, live values and graphs.
- **Analysis** — Damage, DPS, healing, critical hits, item drops, weapon stats, AI roles, slot inheritance and RNG coherence. Custom analysis scripts.
- **Resource packs** — Mod detection, sprite previews and optional sound playback.
- **File tools** — Artwork loading, interrupted log recovery, selection export, compact copies and file splitting.
- **Settings** — Recorder INI editor, keyboard shortcuts, colours, overlay styles, layout and shareable profiles.
- **Updates** — Manual checks and optional checks when Studio or Castle Crashers starts. Downloads require approval.

## Installation

On Windows, Studio first tries OpenGL 2.0 or newer. If that fails during startup, it retries once using Direct3D 12. To skip OpenGL, start the Studio EXE with `--direct3d`. Recording works with Studio closed.

1. Extract the Windows ZIP to a writable folder. Keep the included `resource_packs` folder beside Studio. It contains regular and playback packs for Vanilla and all eight supported mods.
2. To record, close Castle Crashers. If you already have `CastleCrashers\dinput8.dll`, keep it. Otherwise copy `cc-plugins\dinput8.dll` from the Windows ZIP next to `castle.exe`. Copy the matching recorder DLL and helper EXE from `plugins` into `CastleCrashers\plugins`. Replace the previous telemetry pair together and keep all other plugins. The helper handles startup update checks and optional artwork caching.
3. Play and exit normally. Studio can stay closed. The recorder saves the original gameplay log in `CastleCrashers\telemetry-logs`. Caching artwork on exit is off by default.
4. Open Studio and select **Open recording**. Choose the original `.cctlog`. Studio reuses cached artwork or asks if you want to prepare it.

The usual Steam plugin folder is `C:\Program Files (x86)\Steam\steamapps\common\CastleCrashers\plugins`. You can review recordings without installing the game if you have the necessary artwork and packs.

## Updates

In **Check for updates**, the Studio and Castle Crashers startup checks are independent and both are off by default. Open Studio 0.7.9 or later once with **Check when Castle Crashers starts** ticked to register its location. The helper can check while Studio is closed or recording is disabled.

With both game plugins on version 0.7.9 or later, the helper can offer to close the game normally and open a verified copy of Studio for review. Choose **No** to keep playing. Earlier helpers only show a notice. The 0.8.1 helper uses Windows Explorer to open Studio separately from the Steam game session. If it cannot verify Studio or reach the desktop, use **Check for updates** in Studio.

**Update game plugins** is ticked by default. Studio looks for an installed recorder DLL and matching helper. If needed, use **Choose folder…** to select `CastleCrashers` or its `plugins` folder. Untick **Update game plugins** to update only the Studio folder and keep the saved path. Review the files and download size. Installation requires a separate click on **Download and install**.

## Opening recordings

**Open recording** lists the game’s recordings newest first and groups matching original and artwork files. **Open original** skips the cache and the artwork prompt. You can keep this view open alongside the same recording with artwork in another tab. Use **File Explorer** to browse elsewhere. Studio estimates the mod from the file fingerprints and installed resource packs, then checks it when you open the recording.

Use **+** to open another recording in a tab. Switching tabs pauses playback. Use **Ctrl+Tab** to switch tabs, **Ctrl+Shift+Tab** to go back and **Ctrl+W** to close the active tab. Close tabs you no longer need to release their memory.

Each loading tab shows the filename and explains the current step. You can switch tabs or select **Cancel** to stop that load. Cancelling artwork preparation leaves the recording open.

## Loading artwork

Open the original gameplay log. By default, Studio automatically uses valid local artwork when you reopen it. If there is no valid cache entry, Studio asks **Cache artwork now?**

- **Cache artwork now** prepares artwork from installed playback packs. It adds **0 bytes** to your log.
- **Continue without artwork** opens the gameplay data. You can add artwork later.
- **Open artwork copy** appears only when Studio finds a matching older `-art.cctlog`, including copies in `telemetry-logs\with-artwork`. Studio opens that copy only when you select it.

You can switch tabs while Studio indexes a recording or prepares its artwork.

### Missing artwork

**If some PAKs differ**, Studio lists the changed files and can offer **Use pack artwork anyway**. For example, item restocks can change `map.pak` while a killbind changes `main.pak`. The pictures can differ from your session. Studio requires at least one matching recorded hash, a unique closest set of packs and a file for each recorded PAK. For missing files or an ambiguous match, check the original game folder.

Choosing this option caches an **Art preview** locally for this recording and pack set. When you reopen the log, Studio prefers verified artwork and can reuse the preview if needed. The preview leaves the original recording unchanged. Studio excludes scripts from the changed PAKs, hides unverified level guides and leaves preview artwork out of exports. To share an exact copy, use **Check game files…** or **File → Auto artwork** with the matching game files.

1. Choose **File → Auto artwork** to try your installed packs. If you already see **Check game files**, continue to the next step.
2. If the packs cannot supply the artwork, choose the `CastleCrashers\data` folder used for this session. Select **Check PAK hashes**. Checking files leaves the recording unchanged.
3. Review the SHA-256 results. Studio blocks the copy if hashes disagree or a file with a recorded hash is missing. Older logs may allow a match by name alone. Check that the game and mod versions are right before accepting those matches.
4. Choose a new filename and select **Use this folder and build copy**. Studio rechecks the files, opens the new copy and leaves the original untouched. Where possible it links resources already in your packs and adds only the missing ones. Check the results for skipped artwork.

After a crash, wait for the game to close and choose **File → Recover log** before loading artwork. Studio saves a separate copy up to the last recoverable tick. It can then load artwork for that copy. Artwork cannot restore missing events or placements.

## Recording preferences and storage

In **Settings → Recordings**, choose whether to **Reopen the previous recording when Studio starts**. You can also choose when to prepare and load artwork.

- **Use cached artwork when opening recordings** is on by default. Studio loads valid local artwork automatically.
- **Ask to cache artwork when none is available** is on by default. Studio prompts you when you open an uncached log.
- **Cache artwork when the game closes** is off by default. Update both game plugins to 0.7.9 or later before enabling it.

With caching on exit enabled, the helper prepares artwork even when Studio is closed. It runs only if the game exits normally and the recording finishes successfully. It uses the packs in Studio’s `resource_packs` folder. It leaves the original log unchanged and creates no separate artwork copy. If the packs can’t supply the artwork, open the log in Studio and follow the usual prompt.

Studio and the helper share a **512 MiB** cache. When enabling caching on exit, accept the suggested location or select **Choose folder…**, then **Use this folder and enable**. Studio keeps old cache files in their original location. You can see the path and open the active folder in **Settings → Recordings**. The default is `%LOCALAPPDATA%\CastleTelemetryStudio\artwork-cache`. Entries expire after **30 days**. Pause playback and wait for file operations to finish before clearing files. Release the button or move away before two seconds to cancel.

- Hold **Clear artwork cache** for two seconds to free space. Open tabs, recordings and installed packs stay intact. You can cache the artwork again next time.
- **Clear telemetry logs…** permanently deletes **every file and subfolder** under the selected `telemetry-logs` folder, including artwork copies and unrelated files. The folder itself stays in place. Back up anything you want to keep, close Castle Crashers, check the displayed path and counts, tick **I confirm Castle Crashers is closed**, then hold **Permanently clear telemetry logs** for two seconds. This cannot be undone.

## Playback controls

In the **Sounds** panel, select a sound and use **Up** or **Down** to preview neighbouring sounds while paused. Untick a sound to mute it during playback. **All** changes every sound in the filtered list. Clear the search and filters first to change the whole list.

Enable **Sound playback** and **Match speed and pitch** to play music and effects at the timeline speed. Slow playback lowers the pitch and fast playback raises it. This option is off by default. Previews always play at 1×. To replay an earlier loop when resuming partway through a level, enable **Restart music mid-level** in **Sounds**.

**Fit camera** follows and clips to the recorded camera. Empty margins preserve the aspect ratio. Drag or zoom to return to free movement.

Click an entity label and untick **Show labels for all** for its category. Re-enable the category in **Display → Guides → Entity labels**. Expand **Splash magic** or another display category to show or hide individual recorded types. Turning the category off and back on selects every type.

Under **Display → Label and table values**, expand **Targeting** and tick **Current prey**. When the recorded reference matches a player on that tick, Studio shows their name and slot. **Inspect** retains the raw prey reference and shows the signed `body_y` reading separately from **Visual height**.

In **Display → Guides**, tick **Camera bounds** or **Attack hitboxes** to show them. Turn off **Gameplay only** to see your selected overlays. In **Overlays**, choose a style such as **Melee** to customise its colours, line pattern and fill.

Expand **Guides → Entity labels** or **Combat and effects** to choose individual types for the whole recording. A count in brackets shows the number of distinct recorded instances of that type. You can hide the text independently of the artwork. In **Inspect**, untick **Show this placement** to hide a single tracked instance or **Show all** followed by the type name to hide every instance of that type. Restoring the type keeps individually hidden placements hidden.

**Attack hitboxes** (**H**) includes a depth range when Studio can verify it. A separate **Hurtbox targets** cross marks a defender’s ground position. New recordings can show the position at the check. In older logs a uniquely matched sample from the same tick is marked **Target · tick sample**. A cross has no implied size.

Choose **Enabled only** or **Disabled only** to take a snapshot of the matching checkboxes. This works in Art, Sounds, Raw fields and the Display and Inspect field lists. Tick or untick rows without losing your place. Click the current filter to refresh or **Show all** to clear the checkbox filter. Your search stays in place. **Up** and **Down** move in the most recently selected list.

In **Art → HUD → Screen**, untick **Player name tags** to hide all level-start names, shadows and arrows, or click a name or arrow and untick its player row. **Display → Guides → Entity labels** controls Studio’s own labels separately.

In **Art → HUD → Screen**, click the visible item wheel in the scene to select it. Untick its row to hide that wheel or untick **Item wheels** to hide them all. For pause menus, use **Art → HUD → Pause menu**. If an older recording contains no pause frames, you’ll need a new recording with the updated plugin.

Select **Hitbox targets** to find the previous or next tick with an attack check. An area describes where a check occurred. It does not prove that the target took damage. When a Refracted geyser check lacks the target’s range, Studio draws only the recorded width.

At startup, choose **Create shortcut** or tick **Don’t ask again** to skip future prompts. You can also tick **Show Studio in Windows Search** under **Settings → Shortcuts**. Search for **Castle Telemetry Studio** from Start. Studio keeps this shortcut pointed at the new version after an in-app update. Untick it to remove the shortcut.

Drag the edge or corner of the settings window to resize it.

In any open dropdown, use **Up** and **Down** to browse. The list scrolls to keep the highlight visible. Press **Enter** to select the highlighted option or **Escape** to dismiss the list. Your selection in the list behind the dropdown stays in place.

Use **Default** beside a setting to restore just that value. Choose Dark, Light or a named palette in **Settings → Appearance → Presets**. This list stays open after you choose a preset so you can try several in a row. After editing, **Default** beside a colour restores it from that preset. **Reset colours** restores all eight colours. Click outside the list or press **Escape** to keep the last selection and close the list.

**Intelligent randomise** can generate light or dark palettes from any preset. It checks text contrast against panels, windows, buttons and selected rows. Timeline labels adapt to each segment. **Reset colours** restores the starting preset. Studio also updates its running Windows taskbar icon to match the theme. Windows may continue to show the original icon for a pinned shortcut.

Use **Undo** in Settings or press **Ctrl+Z** to reverse up to 48 recent Studio settings changes, including colour and shortcut edits. The history lasts until Studio closes. It cannot restore deleted files or change a saved recorder INI.

Recording rules have their own controls in the INI editor. Save the INI to apply changes on the next launch.

## Recording settings

Open **File → Recording settings (INI)** in Studio. You can do this without opening a log. Check the path at the top. If necessary, choose the Castle Crashers game folder to load its installed INI or create one beside the recorder.

- **Standard rules** lists all 47 settings. Search by description or INI key. To stop logging, untick **Enable recording** and select **Save INI**. This leaves previous recordings alone.
- **Custom rules** lets you select properties from the vanilla reference or the current recording. You can also type names used by a mod. For example, add `wander_timer` to `properties` or `f_EnemyWalk` to `trace_functions`. Keep the default position and health fields. Each list accepts up to 16 names. Automatic discovery already looks for direct actor fields outside the list.
- **INI preview** shows the file that Studio will write. **Default INI** shows the original, commented example and lets you copy it. Expand **Differences from defaults** to compare any changed values.

Use **Save as** to create a separate INI file. The plugin reads `CastleCrashers\plugins\castle-telemetry.ini` when the game starts. Changes affect future recordings. The **Display** checklist only changes playback.

## Resource packs in 0.8.2

Keep both Vanilla packs installed alongside the packs for your mod.

| Pack | Contents |
| --- | --- |
| Vanilla 3.3 | Base art, sound effects, music and reference data |
| BossR 2.0 | Additional artwork, audio and reference data |
| Chaos Unleashed 4.0.7.4 | Additional artwork, audio and mod reference data |
| Crusades 2.1 | Additional artwork, audio and reference data |
| Industrial Prince Mod v5.1.5 | Additional artwork, audio and mod reference data |
| Locked Level 1 1.1 | Additional artwork, audio and mod reference data |
| Refracted 1.2.4 | Additional artwork, audio and mod reference data |
| Troll Mod 5.1.2 | Additional artwork, 62 sound effects, 33 music tracks, 145 level fingerprints and MAIN reference data |
| Vanilla+ 2.6.6.2 | Additional artwork, audio and mod reference data |

## Sharing recordings in 0.8.2

- If Studio loaded all the artwork from packs, share the original gameplay log with anyone who has those same packs.
- If Studio built a copy using game files, share that copy. Recipients need any packs listed under **Resource packs**.
- To include the linked artwork in the file, open the recording with its required packs installed and choose **Resource packs → Save self-contained copy**. Sound playback still uses the regular packs.

**Export selection** saves a tick range. In **Export → Split for sharing**, type or paste the maximum MB per part. Studio shows how many parts it will create. The default is 19 MB including each header. Keep all parts together and open any one of them.

### Privacy

Recording and review are local. Logs can contain player names, on-screen text and script data. Check a recording before sharing it.

## Artwork controls in 0.8.2

In **Positions → Art library → Art**, choose **Level** for scenery and skies or **HUD** for the game interface, screen filters and the pointing hand. A click selects artwork in the current tab. Double-click to select the frontmost visible piece across both tabs. Shift-click selects a shape inside a sprite. Right-click a row and tick **Disable all of this type** to hide every copy. Untick it to restore just the copies that were visible.

**Gameplay only** keeps the view in place. Use **Display → Guides → Entity labels** to show or hide labels by category. **Height guides** draw over the other overlays when enabled. **Off-screen arrows** start off and can be enabled under **Guides**. This leaves the game’s own pointing hand alone. Untick **Display → Guides → Entity circles** to hide the black dots at ground level. To hide the white selection circle, untick **Display → Guides → Position markers**.

**Art → HUD → Pause menu** lists symbols from a matching pack even for older recordings. To replay the actual in-game menus, make a new recording with **Menus and HUD** enabled (`screens=1`) under **File → Recording settings (INI)**.

## Development

### Building the playback packs locally

Use Python 3.11 or newer with `zstandard==0.25.0`. Use a clean Vanilla data folder or ZIP and the supported Vanilla executable. The builder verifies the executable and reads its English text table once for all mods. It never runs the executable. Mods that change the executable are outside the supported scope.

```sh
python build-dependencies/build_playback.py --vanilla data.zip --exe castle.exe --mod refracted Refracted 1.2.4 refracted.zip --out resource_packs
```

Repeat `--mod KEY NAME VERSION SOURCE` for more mods. Each mod reuses identical Vanilla pages. The resulting files contain game resources. Keep them local and out of the source repository.

### Source code

The [native recorder](castle-telemetry/) is a 32-bit Windows plugin. [Studio and the artwork helper](castle-telemetry-studio/) are 64-bit Rust applications. See [Building](BUILDING.md) for testing and packaging, and [Publishing](PUBLISHING.md) for the maintainer’s release checklist. The source tree contains generators for seven synthetic demonstrations. No recordings are checked into the repository. Keep game data, personal captures and compiled packs outside Git.

Original project code is under the [MIT licence](LICENSE). See [third-party notices](castle-telemetry-studio/THIRD_PARTY.md) and the native dependency licences under [third_party](castle-telemetry/third_party/). Game and mod assets have their own terms.

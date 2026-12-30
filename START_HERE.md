# Getting started on Windows

[Download 1.1.5 for Windows](https://github.com/JunkSphere/castle-telemetry/releases/latest/download/castle-telemetry-setup.exe) · [All features](FEATURES.md) · [Changelog](CHANGELOG.md)

You can watch a Castle Crashers recording in Studio without installing the game. To record your own runs, install the recorder alongside Castle Crashers.

| What would you like to do? | Start here |
| --- | --- |
| Watch a recording | [Install Studio](#installing-on-windows), then [open the file](#opening-recordings). |
| Record a run | [Set up the recorder](#installing-on-windows) and [choose what to capture](#recording-settings). |
| Review a fight | [Step through playback](#controls), [compare views](#side-by-side-views), [inspect hitboxes](#recorded-display-and-overlays) or [read a damage report](#analysis). |
| Send a clip | [Export a selection or split a recording](#sharing). |
| Manage an installation | [Find files](#where-files-go), [update](#windows-updates) or [repair and uninstall](#repair-and-uninstall). |

## Installing on Windows

If you already have Studio, see [Windows updates](#windows-updates). A fresh installation resets Studio preferences and, if you install the recorder, its INI file. It keeps your recordings.

1. Close Castle Crashers, Studio and the artwork helper. Run [`castle-telemetry-setup.exe`](https://github.com/JunkSphere/castle-telemetry/releases/latest/download/castle-telemetry-setup.exe). The installer includes Studio and the official resource packs.
2. Choose your language and where to install Studio. You can add a desktop shortcut and choose whether to check for updates at startup.
3. Choose **Studio only** to watch existing recordings without changing the game folder. To record, leave **Studio and game recorder** selected and choose the folder containing `castle.exe`. In Steam, **Browse local files** opens that folder.
4. For recording, leave **Install the loader if missing** ticked. Setup adds `dinput8.dll` only if it is missing. Leave **Log** selected for detailed analysis. You can [export a smaller Demo](#sharing) later.
5. Review the [folders](#where-files-go) and choose **Install**. Leave **Open recordings in Studio** ticked to open recordings from File Explorer.

**Your first recording** — Start Castle Crashers and play as usual. Studio can stay closed. Exit the game normally, open Studio and choose **Manage recordings…**. The newest recording appears first.

New filenames show the UTC start time followed by the day, month and year. For example, `19-18-55_29-12-2026.cctlog` started at 19:18:55 UTC on 29 December 2026. Demos use `.cctdemo`. If the name is already taken, the recorder adds `-2`, `-3` and so on. Older recordings keep their names.

**Adding recording later** — Back up any customised recorder INI. Close Studio and the game, run the installer matching your Studio version and choose **Add the recorder and helper (resets the recorder INI)**. Select the folder containing `castle.exe`. Studio keeps its preferences and recording folder.

## Opening recordings

Choose **Manage recordings…** in Studio or double-click a file in File Explorer. Open a Log (`.cctlog`), Demo (`.cctdemo`) or any one part (`.cctpart`) of a complete [split set](#split-a-recording). Keep all parts together.

- **Name a run.** The first time you open a Log, enter a name or choose **Skip**. Studio remembers your choice. To turn off these prompts, go to **Settings → Recordings**. Choose a Log in **Manage recordings…** and select **Rename…** to set, edit or clear its local display name. You can search by either name. The original filename stays visible and all parts of a split Log share one name.
- **Export without opening.** In **Manage recordings…** (**Ctrl+O**), select a Log, Demo or any part of a complete split set. Choose **Export…** for whole-file options such as compression, Demo conversion and original streams. Studio shows the options available for that recording. **Split for sharing…** and **Extract for playback…** are also available directly. Your current tab and playback position stay the same. See [Export a clip](#export-a-clip-or-smaller-copy) for shorter ranges.
- **Find a run.** Studio lists recordings newest first and groups originals with their artwork copies. Choose **File Explorer…** to browse elsewhere. Each file dialog remembers the last folder you used successfully. Cancelling leaves it unchanged.
- **Find a compressed copy.** The next time you open **Manage recordings…** after compression, Studio selects the saved copy in its folder. It keeps the original session time. The **Compressed** filter finds copies with the suggested `-compressed`, `-max` or `-linked` suffix. For a custom filename, search under **All**.
- **Check a pending time.** Hover over a row for details while Studio reads the start and end times. **Unknown** means Studio could not determine that time from the recording.
- **Check the time and mod.** Session times are in UTC. The ≈ symbol marks an estimate from the original filename and recording clock. Studio estimates the mod from file fingerprints and installed packs, then checks it when you open the recording.
- **Choose artwork.** If prompted, select **Cache artwork now** for pictures or **Continue without artwork** to inspect the gameplay data immediately. **Open original** skips the artwork cache and prompt. See [Loading artwork](#loading-artwork) if anything is missing.

### Compare recordings

Choose **+** or **Ctrl+O** to open another recording. Double-clicking a file in Explorer also opens a new tab in the running Studio window. You can open the same run twice to compare it with and without artwork.

Switching tabs pauses playback. Use **Ctrl+Tab** or **Ctrl+Shift+Tab** to move between tabs and **Ctrl+W** to close the active one and free its memory. You can switch tabs during loading or choose **Cancel** to stop a load. Cancelling artwork preparation leaves the recording open.

### Older recordings

Use **Review file…** to check compatibility without changing the file.

| Status | Meaning |
| --- | --- |
| Legacy | An older format, such as a JSONL log, or an artwork copy with a matching original. |
| Limited | Studio can open the recording, but some capture information is missing. |
| Unsupported | This Studio version cannot open the format. |

On Windows, **Delete…**, when available, asks for confirmation before moving a file to the Recycle Bin. Choose **Keep file** to leave it in place.

## Controls

Press **Space** to start playback. Pause near an event, step through it with the arrow keys and select an actor’s label to see its values in **Inspect**. Studio reconstructs each tick from recorded states and events. It cannot infer missing player actions.

| Action | Default control |
| --- | --- |
| Play or pause | Space |
| Toggle full screen for Studio | G |
| Toggle full screen playback | F |
| Leave full screen playback or Studio full screen | Esc |
| Step back or forward | Left or Right |
| Play backwards or forwards | Hold Left or Right |
| Jump back or forward by 5 seconds | Shift + Left or Right |
| Jump back or forward by 5% of the timeline | Ctrl + Shift + Left or Right |
| Pan or zoom | Drag or scroll |
| Inspect an entity | Select its label |
| Select a scene | Scene visit |

**Fit camera** follows the recorded camera and preserves its aspect ratio. Drag or zoom to move freely. **Gameplay only** above the Positions view hides Studio annotations while keeping the game’s HUD and camera framing. Turn it off to see your overlays again.

Set your own keys and adjust the two jump distances independently in **Settings → Shortcuts**. A jump keeps playback running or paused and stops at either end of the current timeline. When upgrading from 0.9.5, Studio replaces the default **F11** with **G** if that key is free. It keeps custom shortcuts and leaves cleared shortcuts unassigned.

### Side-by-side views

Keep **Positions** playing in the centre and choose **Views → RNG** in the left panel. If the panel is closed, choose **Left → RNG** in the tab bar. To compare actors at the same tick, choose **Entities** from the right panel’s **Views** menu or from **Right** in the tab bar.

Each side lists all views. Selecting a view marked **⇄** swaps the two sides. Drag a divider to resize a panel or choose **Close** to hide it. Set [where links open each view](FEATURES.md#side-by-side-views) in **Settings → Appearance → Panels**. Choose **View → Reset layout** to restore the original layout.

### Music and sound effects

Turn on **Sounds → Sound playback**. It’s off by default and needs the matching resource packs.

By default, if you start or resume mid-song, Studio waits for the next recorded music start. The recording doesn’t store the exact position in the track. You have two options for hearing an earlier loop.

- **Go to music start** jumps back to the tick where the track began. Press **Space** to play from there.
- **Restart music mid-level** keeps your current tick and starts the active loop from the beginning when you resume.

Above 1× speed, enable **Match speed and pitch** to hear audio. With it on, slow playback lowers the pitch and fast playback raises it. Previews always play at 1×.

While paused, select a sound and use **Up** or **Down** to preview nearby sounds. Untick a sound to mute it. **All** applies to the filtered list. Clear the filters first to change the entire list.

### Analysis

Open **Analysis** and choose a report. Studio starts on **Entire recording** and remembers **Tick range** or **Current scene** across reports in the same tab.

In Studio 1.0.0, **Overjuggle** replaces **Damage at 0 HP** in the report list and custom analysis presets. The calculation is unchanged. The **At 0 HP** total excludes the finishing hit.

Click the recording type beside the viewer tabs to open **Session**. If an actor scan timed out, Studio shows the first affected context and tick. New installations allow 4 ms per scan (`snapshot_budget_us=4000`).

For a capture flag, choose **Inspect details** on the timeline to pause and check the selected tick. A missing gameplay world is normal on menus and loading screens. Dropped frames measure playback separately.

## Loading artwork

Open the original recording. Studio automatically reuses valid local artwork. If there’s no matching cache entry, Studio normally asks **Cache artwork now?**

| Choice | What happens |
| --- | --- |
| Cache artwork now | Studio prepares artwork from installed playback packs without changing the recording or its size. |
| Continue without artwork | Open the gameplay data now and add artwork later. |
| Open artwork copy | Open a matching older `-art.cctlog` if one exists, including in `telemetry-logs\with-artwork`. |

If artwork is missing or differs from the game files, objects can look different or appear in a different order.

### Missing artwork

**For a quick preview**, choose **Use pack artwork anyway** if Studio offers it. Some PAK files may differ because of a mod. Studio needs at least one matching recorded hash, a unique closest set of packs and a file for each recorded PAK. Otherwise, check the game files.

Studio saves the **Art preview** locally and prefers verified artwork when available. It keeps any scripts already recorded in the Log, skips scripts from substitute packs and hides unverified level guides. Exports exclude preview artwork.

**For a copy with matching artwork**, use the game files from the original session.

1. Choose **File → Auto artwork** to try your installed packs. If you already see **Check game files**, continue to the next step.
2. If the packs cannot supply the artwork, choose the `CastleCrashers\data` folder used for this session. Select **Check PAK hashes**. Checking files leaves the recording unchanged.
3. Review the SHA-256 results. Studio blocks the copy if hashes disagree or a file with a recorded hash is missing. Older logs may allow a match by name alone. Check that the game and mod versions are right before accepting those matches.
4. Choose a new filename and select **Use this folder and build copy**. Studio rechecks the files, opens the new copy and leaves the original untouched. Where possible it links resources already in your packs and adds only the missing ones. Check the results for skipped artwork.

### Recover an interrupted recording

After a crash, wait for the game to close and choose **File → Recover log** before loading artwork. Studio saves a separate copy up to the last recoverable tick. You can then add artwork to that copy. Artwork cannot restore missing events or placements.

## Recording settings

Open **File → Recording settings (INI)** with or without a recording. Check the path at the top and choose the game folder if needed. The recorder reads `CastleCrashers\plugins\castle-telemetry.ini` when the game starts. Changes apply to future runs. **Display** only affects playback.

| Format | Choose it for | What it keeps |
| --- | --- | --- |
| **Log** (`.cctlog`, default) | Analysis or later conversion to a Demo | Random number draws, detailed actor data and the order of property changes within each tick. |
| **Demo** (`.cctdemo`) | Smaller playback files with individual event times | Combat events, selected actor data and timestamps for recorded events. It omits random draws and the order of property changes within each tick. |
| **Reduced Demo** (`.cctdemo`) | Smaller playback files | The same event types as Demo, with fewer timestamps for drawing updates, function calls, camera samples and player names. Tick timing, input, sound and actor timestamps, and call durations remain. |

**Both Demo modes are a work in progress.** Some characters, animations or effects may be missing or look wrong. You cannot convert a Demo back into a Log.

Choose a preset, review the changes, then select **Apply to draft** and **Save INI**. Use **Save as** to create a separate file.

- In **Standard rules**, search by description or INI key. To stop logging, untick **Enable recording** and select **Save INI**. This leaves previous recordings alone.
- To see which actors a projectile reached, choose **Log** and enable **Attack checks and hitboxes** and **Record projectile contacts** under **Standard rules → Gameplay**. Save the INI and restart the game. Open [Hitbox targets](FEATURES.md#projectile-contacts) with **Ctrl+H** in the new Log.
- To [trace animation clips](FEATURES.md#clip-tracing) in a **Log**, open **Standard rules → Gameplay**. Set **Player slot for clip tracing** to 1 for the first player and leave **Enemy slot for clip tracing** at 0. Save the INI and restart the game. Set both to 0 to stop tracing.
- To compare requested movement with the actual step, choose **Log** and enable **Record movement requests and results** under **Standard rules → Gameplay**. To inspect the receiver and any verified actor arguments with recorder 1.1.0, enable **Random number generation (RNG)** and **Record random(n) call sites**. Select **Save INI** and restart the game. Open the new Log in [Entities](FEATURES.md#movement-requests) or [RNG](FEATURES.md#random-call-sites).
- For a new **Log**, open **Standard rules → Gameplay**. Select **Record input checks in order** to keep the first 128 checks per tick. Leave **Damage and healing** on to capture individual health changes and potion details when available. Select **Save INI** and restart the game. See [ordered input checks](FEATURES.md#ordered-input-checks) and [health changes and potion use](FEATURES.md#health-changes-and-potion-use).
- In **Custom rules**, choose properties from the Vanilla reference or the current recording. You can also type names used by a mod. For example, add `wander_timer` to `properties` or `f_EnemyWalk` to `trace_functions`. Keep the default position and health fields. You can select up to 24 properties and 16 functions. Automatic discovery already looks for direct actor fields outside the list.
- **INI preview** shows the file that Studio will write. **Default INI** shows the original, commented example and lets you copy it. Expand **Differences from defaults** to compare any changed values.

### Disable recording in the INI

To disable recording, close the game and set `enabled=0` in the `[telemetry]` section of `CastleCrashers\plugins\castle-telemetry.ini`. If there is no INI, create it beside the DLL with just these lines.

```ini
[telemetry]
enabled=0
```

Set `enabled=1` to record again on the next launch. This does not change existing recordings or the optional game startup check.

### MAIN and level scripts

With the matching recorder and helper from 0.9.7 or later, a Log can save one gameplay block per version of MAIN and each visited level, including modified PAKs.

1. Open **Session → SWF code** below **Contexts** to see the original frames and any gaps. MAIN normally uses frame 2. Levels usually use frame 1, though some mods use frame 2. **AS calls** shows functions observed on a selected tick.
2. Select **Export SWF code…** and choose a destination. In the new `SWF-code` folder, open `index.json` and find the movie’s `gameplay_doaction` filename. The `.bin` file contains the original bytecode.

From the Studio folder, you can also run `.\castle-telemetry-studio.exe export-code "run.cctlog" -o "run-code"` with a new output folder.

For older Logs with missing code, try **File → Auto artwork** with the exact game files used for the recording. A preview pack cannot restore missing mod code.

## Sharing

**Check the contents first.** Recordings can include player names, text and private mod code. Even a short Log selection can include entire scripts. Both Demo formats omit captured gameplay code, but embedded artwork can still contain scripts. Check the mod author’s permissions before sharing.

### Speed up a compressed recording

When Studio detects compression that can slow down seeking, it offers **Extract for playback…** before it loads the timeline. Choose **Open as is** to continue with the compressed recording. Tick **Do not ask again** to skip this prompt in future. To restore it, enable **Settings → Recordings → Suggest extraction for slow recordings**.

Choose **File → Extract for playback…** and select a Log, a Demo or any part of a complete split set. You can do this before opening the recording. If it is already open, use **Export → Extract for playback…**.

Choose a new filename. Studio extracts the recording once and opens the copy. To save the copy without opening it, use **Manage recordings… → Extract for playback…** instead. This can take a while and use considerably more disk space. Use the copy for repeat viewing and keep the original for sharing. Both contain the same recorded data and need the same linked resources.

### Export a clip or smaller copy

- **On the timeline**, press **Ctrl+E** and set the first and last ticks with the handles or type their numbers.
- **Without opening a tab**, press **Ctrl+O**, select the recording or any part of its complete split set and choose **Export…**. Tick **Export selection** and enter **Context**, **First tick** and **Last tick**. Both endpoints must exist in the selected context.

Choose **Save selection…** and a new filename to keep the original format and include both endpoints. For a single tick, enter its number in both fields. For the whole recording, leave **Export selection** unticked.

| Goal | Choose | Result |
| --- | --- | --- |
| Compress a Log or Demo | **Save compressed copy…** | Keeps the original format, timing, events, random draws and embedded artwork. You can also open one part of a complete split set and save it as one file. |
| Compress a Log further | **Save with maximum compression…** | Preserves all recorded data and checks that the original streams can be restored exactly. It can use more time and memory. |
| Share playback from a Log | **Save as Demo…** or **Save as Reduced Demo…** | Creates a separate [Demo](#recording-settings). The original Log stays intact. |

Studio tries different ways to store repeated movements, timestamps and events. An already compressed file may stay the same size. Studio may rebuild cached artwork for the copy on first open. **Compact copy** is a separate tool that can remove timing records or replace embedded artwork with pack references.

**Compatibility.** Standard compression and Demos require Studio 0.9.2 or newer. Use 0.9.5 or newer for pack links to Frost King teleport frames and 0.9.7 or newer to inspect scripts or open copies with newly linked artwork. Maximum compression can require 0.9.9 even after another standard save. Keep the original for anyone using an older viewer or if you need its original file hash.

### Link recorded code to a pack

Choose **Export selection → Save with linked code…** for a clip or **Export → Save with linked code…** for a complete Log. Vanilla script links require Studio 0.9.9 or newer. Mod links require 1.0.0 or newer. Studio uses maximum compression for a complete Log and keeps the linked copy only if it saves space.

Choose an installed pack under **Mod** for both Analysis and linked exports. Studio remembers the choice locally for recordings with the same set of movie names and PAK fingerprints, regardless of row order or duplicates. It ignores missing packs. **Auto-detect mod** forgets the choice. **Embedded MAIN (from log)** and **Recorded only** create no new links.

Studio keeps each MAIN or level script in full unless it can verify that a reference or patch saves space and restores the exact script. Recipients need the matching playback packs to read linked scripts. They can still play the recording without those scripts. To avoid adding links, use **Save with maximum compression…** or **Save selection…**.

### Share artwork

- If Studio loaded all the artwork from packs, share the original gameplay log with anyone who has those same packs.
- If Studio built a copy using game files, share that copy. Recipients need any packs listed under **Resource packs**.
- To include the linked artwork in the file, open the recording with its required packs installed and choose **Resource packs → Save self-contained copy**. Sound playback still uses the regular packs.

For older recordings with embedded artwork, **Resource packs → Save smaller copy** can replace matching resources with links to the listed packs. Keep the full recording.

### Split a recording

Choose **Export → Split for sharing** and enter a limit per part in MiB. Studio accepts decimals such as `19.5` and previews the part count. The **20 MiB** default (20,971,520 bytes) includes the 128-byte header. Updates and repairs preserve your custom limit in bytes. The command-line `split --limit` option also takes bytes.

Send every part. Keep the parts in one folder and open any one of them. Studio 0.9.7 and later accept identical copies. If two copies disagree, put one complete set from a trusted source in a fresh folder and open a part there.

### Command-line exports

To link recorded code in a complete Log, use `compress run.cctlog --link-code --max-compression -o run-linked.cctlog`. Omit `--max-compression` for standard compression. For a clip, use `export-selection run.cctlog 2 100 500 --link-code -o clip.cctlog` with your context and tick range. For either command, use `--link-code --mod "Troll Mod 5.1.2"` with the exact installed label, or omit `--mod` for automatic detection.

For Demo exports, `save-demo --max-compression` tries stronger lossless compression. Use `save-demo --compact-timing` to export a Reduced Demo. Both options are off by default.

## Recorded display and overlays

**Display** controls visibility and **Inspect** shows details for the selected actor. On a fresh installation, camera bounds and health bars appear over gameplay, with a separate **Player inputs** row for each player above Positions. A repair preserves your settings.

### Hitboxes and guides

In **Display → Guides**, tick **Attack hitboxes** (**H**) or **Camera bounds**. Turn off **Gameplay only** to see the selected overlays. **Height guides** draw over the other overlays. **Off-screen arrows** start off and are separate from the game’s pointing hand.

- **Attack hitboxes** include a depth range when Studio can verify it. Untick **Hitbox labels** to hide names and ranges while keeping the boxes visible. Choose **Hitbox targets** to jump to the previous or next attack check. A check alone does not prove damage. For a Refracted geyser without a known target range, Studio draws only the recorded width.
- Enable **Hurtbox targets** to mark a defender’s ground position with a cross. It shows the recorded position at the check when available. For older Logs, **Target · tick sample** identifies a uniquely matched position from the same tick. The cross does not indicate the target’s size.
- Untick **Entity circles** to hide the black ground markers or **Position markers** to hide the white selection circle.
- Open **Overlays** and choose a style such as **Camera bounds** or **Melee**. Preview its colours, line pattern and fill. Choose another style or click outside the menu to finish.

### Labels and actors

In **Display → Guides**, tick or untick **Entity labels** to show or hide your chosen labels without expanding the list. Use the arrow beside the checkbox to access **Enable all**, **Disable all** and individual categories.

**Display → Guides → Entity labels → Steady labels** keeps labels in place where possible during playback and single-tick steps. The values and connecting lines still follow each tick. Adjust **Label size** from 50% to 200% with the slider, the **−** and **+** buttons or **Alt + scroll** over the scene. You can assign keys in **Settings → Shortcuts → Camera**.

To see only player labels, choose **Display → Guides → Entity labels → Disable all** and tick **Players**. You can also click a label and untick **Show labels for all** for its category. These choices leave sprites and health bars unchanged. Assign keys for labels or **Gameplay only** in **Settings → Shortcuts**.

Expand **Splash magic** or another category to choose individual types. The count in brackets shows the number of distinct recorded instances. Turning a category off and back on selects every type. In **Inspect**, untick **Show this placement** to hide a single tracked instance or **Show all** followed by the type name to hide every instance of that type. Restoring the type keeps individually hidden placements hidden.

Under **Display → Label and table values**, expand **Targeting** and tick **Current prey**. When the recorded reference matches a player on that tick, Studio shows their name and slot. **Inspect** retains the raw prey reference and shows the signed `body_y` reading separately from **Visual height**.

Choose **Enabled only** or **Disabled only** to take a snapshot of the matching checkboxes. This works in Art, Sounds, Raw fields and the Display and Inspect field lists. Tick or untick rows without losing your place. Click the current filter to refresh or **Show all** to clear the checkbox filter. Your search stays in place. **Up** and **Down** move in the most recently selected list.

## Artwork controls

In **Positions → Art library → Art**, choose **Level** for scenery and skies or **HUD** for the game interface, screen filters and the pointing hand. A click selects artwork in the current tab. Double-click to select the frontmost visible piece across both tabs. Shift-click selects a shape inside a sprite. Right-click a row and tick **Disable all of this type** to hide every copy. Untick it to restore just the copies that were visible.

Under **Art → HUD**, choose the part of the game interface to inspect.

- Use **Screen → Player name tags** to hide or show level-start names, shadows and arrows. Click a name or arrow to change one player’s row. Studio’s own entity labels have separate controls.
- Use **Screen → Item wheels** to control all item wheels. Click a visible wheel in the scene and untick its row to hide just that wheel.
- **Pause menu** lists symbols from a matching pack even for older recordings. If the actual pause frames are missing, record a new run with **Menus and HUD** enabled (`screens=1`) under **File → Recording settings (INI)**.

The item wheel and HUD counters use values captured from the game’s text fields on that tick. Missing readings leave those counters blank. Some menu labels can use English text from the matching resources. You can check inventory and other internal attributes in **Inspect**. The optional **HP telemetry overlay** shows internal health separately.

## Studio settings

Open **Settings → Appearance → Language** to choose from 14 languages and regional variants. **Default** restores the installation language. Code, filenames and recorded values keep their original spelling.

- Drag a corner or edge to resize Settings. In a dropdown, use **Up** or **Down** to browse, **Enter** to select and **Esc** to close it.
- **Default** beside a setting restores that value. **Undo** or **Ctrl+Z** reverses up to 48 recent Studio settings changes until Studio closes. It cannot restore deleted files or change a saved recorder INI.
- In **Settings → Shortcuts**, tick **Show Studio in Windows Search** and search for **Castle Telemetry Studio** from Start. The shortcut keeps your theme’s helmet colours when Studio closes and points to the new version after an in-app update. Untick it to remove the shortcut.
- In **Settings → Appearance**, open **Colours** and use **Up** or **Down** to preview a preset. Press **Enter** or click a preset to apply it and close the list. **Esc** or a click outside the list restores the last confirmed colours. Editing a colour marks the preset **(modified)**. **Revert** restores one colour or the selected preset. **Reset colours** restores all eight colours. Choose **Intelligent randomise** to generate palettes with contrast checks. Timeline labels adapt to each segment.

Changing the accent or panel colour asks Windows to refresh the taskbar and recording icons. Your default apps stay the same.

## Recording preferences and storage

In **Settings → Recordings**, choose whether to **Reopen the previous recording when Studio starts**. You can also choose when to prepare and load artwork.

- **Use cached artwork when opening recordings** is on by default. Studio loads valid local artwork automatically.
- **Ask to cache artwork when none is available** is on by default. Studio prompts you when you open an uncached log.
- **Cache artwork when the game closes** is off by default. Enable it in Setup or later in Studio with the matching recorder and helper installed.

With caching on exit enabled, the helper uses your configured packs after a normal game exit and a successful recording, even if Studio is closed. It leaves the recording unchanged. If packs cannot supply the artwork, [check the original game files](#missing-artwork).

Studio and the helper share a **512 MiB** cache. Entries expire after **30 days**. To change the suggested location when enabling caching on exit, select **Choose folder…**, then **Use this folder and enable**. Previous cache files stay where they were. Open the active folder in **Settings → Recordings**.

### Clear cached artwork or recordings

Pause playback and let file operations finish first. Release the button or move away before two seconds to cancel.

- **Clear artwork cache** frees space without affecting recordings, open tabs or installed packs. Hold for two seconds. You can regenerate the artwork later.
- **Clear telemetry logs…** permanently deletes **every file and subfolder** under the selected `telemetry-logs` folder, including unrelated files. It leaves the folder itself in place. Back up anything you want to keep and close Castle Crashers. Verify the displayed path and counts, tick **I confirm Castle Crashers is closed**, then hold **Permanently clear telemetry logs** for two seconds. This cannot be undone.

## Windows updates

In Studio 0.9.4 and later, choose **Resource packs → Check for updates** to compare installed or portable files with the latest release. You can also restore missing official packs on the current version.

1. Review the file list and download size. Leave **Update game plugins** ticked for script capture and automatic helper shutdown. Untick it to keep your current recorder and helper.
2. Close Castle Crashers, finish any file operations and choose **Download and install**. Studio requests only the changed or missing files and checks their SHA-256 hashes. If the server ignores partial requests, Studio downloads and verifies the full ZIP.
3. Choose **Restart Studio** to use the updated files. Your INI, loader, other plugins, custom packs and recordings stay in place.

Studio backs up the files it replaces so it can roll back a failed update. Tick **Keep backups after updating** before installing to keep those copies in `telemetry-update-backups` for manual recovery.

### Startup checks

In **Check for updates**, choose whether to check when Studio or Castle Crashers starts. Both options are off by default. Checks request public release information from [GitHub](https://github.com/JunkSphere/castle-telemetry/releases/latest). They send no recordings, player names, local paths or preferences.

When the Studio startup check is enabled, hover over **Studio updates** to see progress or the result. A tick means you are up to date. Select **!** to review a failed check and retry. Available updates open for review.

When the optional game startup check finds an update while Studio is open, **Studio updates ↑** appears in the toolbar. Select it when you are ready to review the update. The helper leaves the game in focus.

With Studio closed, the helper waits for the game window before offering to close Castle Crashers and open a verified copy of Studio. Choose **No** to keep playing. **Yes** asks the game to close normally. Unsaved progress may be lost. You still approve the download and installation separately.

### If the game or helper blocks an update

To get this behaviour, keep **Update game plugins** ticked when updating to 1.0.1. If [the launch issue](https://github.com/JunkSphere/castle-telemetry/issues/2) persists, untick **Check when Castle Crashers starts** and check manually in Studio.

If the game is closed and Studio is waiting, look for a **Castle Telemetry updates** window and let any manual artwork jobs finish. From 0.9.7, Studio asks matching automatic helpers to stop and waits up to ten seconds. If the warning remains, check the named process ID in **Task Manager → Details** and retry after it exits. A stuck helper from 0.9.4–0.9.6 may need to be ended there once.

### Moving from older versions

Version 1.0.3 changes the default folder from `%LOCALAPPDATA%\Programs\Castle Telemetry Studio` to `%LOCALAPPDATA%\Programs\Castle-Telemetry-Studio`. Setup handles the move automatically. After an in-app update, close the updated Studio with Castle Crashers closed to finish the move. If the destination already exists, Studio leaves both folders alone. Portable copies and custom installations keep their paths.

**Upgrading from 0.9.0–0.9.3** — Close Castle Crashers and the artwork helper. Choose **Download and run Setup** to move to the latest stable version. Studio verifies the installer before opening it. Choose **Update this installation** to keep your settings and recordings. If you use the recorder, leave **Update game plugins** ticked for this upgrade so that Setup can move both game components to their new filenames.

**Moving from 0.8** resets all Studio preferences, including shortcuts, colours and folder choices. Installing the recorder also resets its INI. Save a copy of any settings you want to refer to later. Setup leaves recordings, custom packs and existing cached artwork where they are. Choose their existing folders to reuse them.

## Installation and maintenance

### Where files go

Setup suggests separate, writable folders on a local drive. You can change them before installing. Avoid symbolic links and junctions.

| Contents | Default location | Purpose |
| --- | --- | --- |
| Studio | `%LOCALAPPDATA%\Programs\Castle-Telemetry-Studio` | The program, notices and uninstaller for your Windows account |
| Resource packs | `resource_packs` under the Studio folder | Graphics, sounds and analysis data for Vanilla and supported mods |
| Recordings with the recorder | `CastleCrashers\telemetry-logs` | Original gameplay files to keep, back up or share |
| Recordings for playback only | `Documents\Castle Telemetry\telemetry-logs` | First folder Studio browses for recordings |
| Artwork cache | `%LOCALAPPDATA%\CastleTelemetryStudio\artwork-cache` | Reusable local artwork that can be regenerated |

The usual Steam game folder is `C:\Program Files (x86)\Steam\steamapps\common\CastleCrashers`. If Steam uses another library, use its **Browse local files** command to find `castle.exe`. Setup uses your Windows account and needs write access to the selected folders.

From 0.9.4, Setup installs `castle-telemetry-studio.exe` in the Studio folder. With recording enabled it places `castle-telemetry.dll` and `castle-telemetry.ini` in `CastleCrashers\plugins` and `castle-telemetry-art.exe` in `CastleCrashers\CastleTelemetry`. The optional cc-plugins loader goes beside `castle.exe`. The portable ZIP keeps version numbers in its filenames.

Setup checks the names and SHA-256 hashes of old recorder and helper files. A test build can have the same filename as a release and a different hash. If an unrecognised recorder blocks installation, move the file named in the warning out of `plugins` and keep it for inspection. Leave the INI, loader and unrelated plugins in place.

### Troubleshooting

- **Recordings open in another app.** In Setup, choose **Open Windows default app settings** on the last screen, or open **Settings → Apps → Default apps** in Windows. Choose Castle Telemetry Studio for the affected file type. Updates and repairs keep your Setup choices.
- **Studio will not start.** Studio tries OpenGL 2.0 or newer and retries once with Direct3D 12 if OpenGL fails. To start with Direct3D 12, run the Studio executable with `--direct3d`.

### Repair and uninstall

For a missing official pack, try [Check for updates](#windows-updates) first. For repair or removal, close Studio, Castle Crashers and the artwork helper.

- **Repair.** Run the installer matching your Studio version. Choose **Repair this installation**, or **Update this installation** if you last ran Setup for an earlier version. Both preserve your settings.
- **Remove.** Choose **Uninstall Studio** in Setup or remove **Castle Telemetry Studio** in **Windows Settings → Apps**. To use the current recording removal controls with an older installation, run the latest installer and choose **Uninstall Studio**.

Setup removes Studio, its managed resource packs, settings and caches, the recorder and the artwork helper. It removes the recorder INI if Setup created it. It keeps custom files and other mods. From 1.0.2, uninstalling always leaves `dinput8.dll` beside `castle.exe`, even if Setup installed it and the plugins folder is empty.

After an in-app update from an older version, restart Studio once before uninstalling. If the older uninstaller runs first, it may stop before removing anything to protect the shared loader. Run uninstall again to finish.

**Recordings are kept by default.** To permanently remove them, check the folder shown in the dialog and tick **Also delete recordings and remove the folder if empty**. Choose **Uninstall Studio**, then hold **Hold to delete recordings** for two seconds. You can also focus that button and hold Space. Release early or move off the button to stop the countdown. Cancel to leave the recordings in place.

This removes recognised `.cctlog`, `.cctdemo` and `.cctpart` files directly in the displayed folder. Setup removes the dedicated `telemetry-logs` folder once it is empty. Other files, subfolders and custom folder roots stay in place. Silent uninstall always keeps recordings.

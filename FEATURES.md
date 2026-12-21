# Castle Telemetry 1.0.0 features (in development)

Castle Telemetry aims to record each Castle Crashers play session exactly as it happened. Studio reconstructs gameplay tick by tick from recorded states and events. It doesn’t simulate missing player actions. If visual details are missing, Studio may use fallback artwork or draw objects in a different order. When you start playback partway through a song, Studio waits for the next recorded music cue by default.

You can inspect a single simulation tick or compare several recordings without installing the game.

[Installation guide](START_HERE.md) · [Version history](CHANGELOG.md)

| I want to… | Where to start |
| --- | --- |
| Find a run and replay a fight | [Recordings and tabs](#recordings-and-tabs) · [Playback and camera](#playback-and-camera) |
| See the game art or hide particular objects | [Artwork and resource packs](#artwork-and-resource-packs) · [Art library](#art-library) |
| Check what hit me | [Display and hitboxes](#display-and-hitboxes) · [Actors and attributes](#actors-and-attributes) |
| Listen to a track or mute a sound | [Music and sound effects](#music-and-sound-effects) |
| Investigate a mod or compare damage | [Analysis and diagnostics](#analysis-and-diagnostics) · [Recording rules](#recording-rules) |
| Send someone a clip | [Sharing and recovery](#sharing-and-recovery) |
| Change shortcuts, free space or update Studio | [Settings and storage](#settings-and-storage) · [Updates](#updates) |

## What’s changing in 1.0.0

**Analysis → Overjuggle** is the new name for **Damage at 0 HP**. The report and its custom analysis preset still use the same calculations. The **At 0 HP** total excludes the finishing hit.

Hitbox labels keep attack names and verified ranges. Studio omits “Depth unknown” when the recording lacks a verified depth.

In the 1.0.0 preview, **Export → Save with linked code…** works with complete Logs that contain recorded scripts. Studio uses maximum compression and keeps the linked copy only if it is smaller than the ordinary compressed copy. For a clip, choose **Export selection → Save with linked code…**.

Choose an installed pack under **Mod** for Analysis and optional linked exports. Studio remembers your choice locally for Logs with the same set of movie names and PAK fingerprints, regardless of row order or duplicates. It ignores the choice if the pack is missing. **Auto-detect mod** forgets it. **Embedded MAIN** and **Recorded only** create no new links.

Studio checks MAIN and level scripts against mod and Vanilla playback packs. It keeps the full block unless it can verify that a reference or patch saves space and restores the exact script.

## What changed in 0.9.9

**Export → Save with maximum compression…** can shrink a complete Log or an exported Log selection. Studio preserves all recorded data and checks that the original streams can be restored exactly. Allow extra time and memory for large Logs. **Use Studio 0.9.9 or newer to open the copy.** Keep the original for anyone using an older version.

**Export selection → Save with linked code…** can store a reference for an unchanged gameplay script or just the differences for a modified one. Studio keeps the full script if it cannot verify the result or the link saves no space. Reading linked scripts requires Studio 0.9.9 or newer and the matching Vanilla playback pack. Without the pack, you can still play the recording. Choose **Save selection** to include captured scripts in full.

**Split for sharing…** now uses MiB. The default is 20 MiB per part including the header. Studio keeps existing custom limits.

## What changed in 0.9.8

**Export selection** saves clips faster. For a Log, Studio copies unchanged records and uses multiple CPU cores to compress large selections. For a Demo or Reduced Demo without embedded artwork, Studio skips the temporary Log and checks the finished Demo before saving it.

**Save compressed copy…** tries aligning RNG records and keeps the smaller encoding. You can use it on a Log that was already compressed by an older version. Studio preserves the exact event timings, actor data, RNG draws and embedded artwork. For the smallest Log, run `castle-telemetry-studio.exe compress "run.cctlog" --max-compression --output "run-max.cctlog"` from the Studio folder. Choose a new filename and allow extra time.

## What changed in 0.9.7

The recorder and helper can save [MAIN and level scripts](#main-and-level-scripts) directly in a Log, including modified versions. You can export the recorded gameplay blocks without the original game installation.

Studio accepts identical copies of split parts, asks automatic artwork helpers to exit before updating and shows startup stages and session details in **Unscoped / stats**.

## What changed in 0.9.6

**View → Full screen** (**G**) toggles the Studio window. **View → Full screen playback** (**F**) expands Positions with your chosen overlays. Press **F** again or **Esc** to return to your previous tab and window mode. You can change both keys under **Settings → Shortcuts**.

When you upgrade from 0.9.5, Studio changes the default **F11** shortcut to **G** if that key is free. It keeps custom shortcuts and leaves cleared shortcuts unassigned.

On Windows, the [startup check](#updates) shows progress and keeps errors available for review. The Windows Search shortcut keeps your selected helmet colours after Studio closes.

## What changed in 0.9.5

Studio added separate full screen controls for the window and playback. New profiles show player inputs above Positions. King uses crown yellow, gold and purple with an orange timeline. Cultist uses rose for inactive segments. The Open Face Gray Knight preset keeps your saved edits under its corrected name. The Frost King's teleport follows the recorded animation even when the game disables his AI. Studio can recover a missing coordinate from a matching drawing on the same tick.

The [Linux and macOS previews](docs/desktop-preview.md) open the same Logs, Demos and split files as Windows.

## What changed in 0.9.4

After the one-time upgrade from 0.9.3 through Setup, [Studio updates](#updates) download changed files directly. You can also restore missing official packs without reinstalling Studio.

Twelve character presets have distinct helmet colours for the shell and visor. Unedited presets pick up the revised palette automatically. Your custom colours stay in place.

## What changed in 0.9.3

Setup selects **Log** by default. Choose **Demo** or **Reduced Demo** for smaller playback files. See [recording rules](#recording-rules) for the timing and analysis differences.

**Split for sharing** starts at 20 MB per part on new installations. Setup and Studio use the new tapered helmet. Gold has brighter highlights, and the appearance menu has 65 presets.

## What changed in 0.9.2

**Save compressed copy…** uses lossless compression for Logs and Demos. Studio can also export a selection from a recovered recording. The recordings list now opens while Studio checks session times and split files in the background.

## What changed in 0.9.1

Open another recording from Explorer to keep the current session in a separate tab. Studio now displays session times in UTC. File dialogs remember the last successful location for each operation.

At 1× speed, hover over **Dropped frames** to compare the recorded timing with the timing of Studio’s displayed ticks. The panel tracks up to 240 intervals in the current scene. It distinguishes missing tick numbers in the source from ticks that Studio skipped. Changing scenes or toggling the HUD list starts a new sample. The panel measures changes in the viewer, including any time spent waiting on decoding or updating the interface.

## What changed in 0.9.0

Run Windows Setup to choose your language, where Studio saves files, shortcuts, update checks and optional game integration. A fresh installation resets Studio preferences. Run the same installer again to add recording, repair or uninstall. Uninstall keeps recordings by default. Deleting them requires a separate two-second hold. Shared loaders and custom files stay in place.

The recordings list distinguishes playable older files from unsupported recordings. Missing features alone do not make a file unusable. Review an unsupported file before sending it to the Windows Recycle Bin.

## What changed in 0.8.2

- Browse any dropdown with **Up** and **Down**. The list scrolls to keep the highlighted choice visible. Press **Enter** to select it or **Escape** to close the list.
- Reopen an original Crusades 2.1 recording with the matching playback packs to see the Frost King during his recorded attacks.
- **Inspect** gives **Visual height** and the recorded `body_y` separate rows in narrow sidebars. Hover over the height for the body clip offset. Scroll sideways to read long fields and comparisons.
- **Live values**, **Entities**, graphs and the timeline make room for long values. Analysis tables and their clipboard copies retain the available precision.
- In **Sounds**, a volume of 1 means full volume and 0 means silence. Pan runs from −1 on the left through 0 in the centre to +1 on the right.

## What changed in 0.8.1

- Start Studio with OpenGL and retry automatically with Direct3D 12 if graphics initialisation fails on Windows.
- Check regular and playback pack availability together and preview artwork after edits to one or more PAK files.
- Restore colours from the selected preset, update the taskbar icon and open Overlays on Camera bounds.
- Use the optional cc-plugins loader for first-time recording installations.

See the [0.8.2 changelog](CHANGELOG.md#082) for fixes and earlier versions.

## Recordings and tabs

With the recorder installed through **cc-plugins**, play normally. Studio can stay closed. The recorder writes gameplay logs to `CastleCrashers\telemetry-logs`. The game uses 30 simulation ticks per second. Studio uses the recorded timestamps for playback.

- **Open recording** lists recent logs with a date, size, artwork status and estimated mod. Search by name or date, filter by file type, then use **Up**, **Down** and **Enter** to open a result.
- **Folder** changes the directory being searched. **File Explorer** lets you browse elsewhere. You can also drop a recording into Studio.
- **Open original** skips the artwork cache and the artwork prompt. Use it to inspect data immediately or compare with a related artwork copy.
- **+** opens another tab. Each tab remembers its position, zoom and selected actor. Changing tabs pauses playback. Close unused tabs to free memory.
- Each loading tab shows the filename and explains the current step. You can switch tabs or select **Cancel** to stop that load. Cancelling artwork preparation leaves the recording open.

| Default control | Action |
| --- | --- |
| Ctrl+O | Open a recording |
| Ctrl+Tab or Ctrl+Shift+Tab | Switch to the next or previous recording |
| Ctrl+W | Close the current recording |
| Ctrl+1, Ctrl+2, Ctrl+3 or Ctrl+4 | Switch to Positions, Entities, AS calls or RNG |
| Ctrl+B | Show or hide the display sidebar |
| Ctrl+L | Show or hide the Art library |
| Ctrl+Comma | Open Settings |
| F1 | Open Help |

## Playback and camera

**Positions** shows the action at the selected tick. Click a division on the timeline or use **Scene visit** to return to a particular visit to a map or level. Each context follows a game runtime and has its own timeline.

| Default control | Action |
| --- | --- |
| Space | Play or pause |
| Left or Right | Step one tick backwards or forwards |
| Hold Left or Right | Play in that direction at the selected speed. Release to pause. |
| Page Up or Page Down | Jump to the previous or next scene |
| Home or End | Jump to the first or last tick |
| Drag or scroll | Pan or zoom |
| C | Centre on the recorded camera |
| Plus or Minus | Zoom in or out |

- **Fit camera** follows the recorded view and clips the scene to its bounds. Margins preserve the aspect ratio. Click it again, drag or zoom to leave this view.
- **Follow camera** tracks the action while keeping your zoom. **Fit all entities** shows how far apart the actors are. **Fit level** frames the level artwork.
- **Gameplay only** hides Studio’s annotations without moving the camera or hiding the game’s HUD. Switch it off to restore your choices.
- **Screen shake** applies the camera rotation recorded by the game. Turn it off for a steadier view.

## Artwork and resource packs

The Windows ZIP includes nine regular packs and nine playback packs. Keep them together in `resource_packs` beside Studio. Studio can also read playback packs in the older `resource_packs/playback` subfolder. Mod packs reuse matching resources from Vanilla.

| Edition | Regular pack | Playback pack |
| --- | --- | --- |
| Vanilla 3.3 | Base | Base |
| BossR 2.0 | Yes | Yes |
| Chaos Unleashed 4.0.7.4 | Yes | Yes |
| Crusades 2.1 | Yes | Yes |
| Industrial Prince Mod 5.1.5 | Yes | Yes |
| Locked Level 1 1.1 | Yes | Yes |
| Refracted 1.2.4 | Yes | Yes |
| Troll Mod 5.1.2 | Yes | Yes |
| Vanilla+ 2.6.6.2 | Yes | Yes |

**Regular packs** supply sounds, mod reference data and resources used by older art copies. **Playback packs** provide the movie, font and text data Studio needs to rebuild artwork. An estimated mod name helps identify the run. Studio checks the recorded file fingerprints before choosing artwork.

To prepare artwork before you open a log, update both game plugins to 0.7.9 or later and tick **Settings → Recordings → Cache artwork when the game closes**. This is off by default.

After a normal exit, the helper processes only successfully completed recordings, even with Studio closed. It reads packs from Studio’s `resource_packs` folder and writes to the shared cache. Confirm the suggested folder or choose another in **Settings → Recordings**. The default is `%LOCALAPPDATA%\CastleTelemetryStudio\artwork-cache`. The original log stays unchanged and no separate artwork copy is created. If the packs are insufficient, Studio can still prompt you when you open the log.

1. Open the original `.cctlog`. Studio reuses valid cached art. Choose **Cache artwork now** when prompted to prepare missing art.
2. To start without art, choose **Continue without artwork**. Use **File → Auto artwork** later. **Open artwork copy** opens a matching older `-art.cctlog` when available.
3. If no installed set matches, choose the game’s `data` folder for that run and select **Check PAK hashes**. Review any files matched only by name, especially for older logs.
4. Choose **Use this folder and build copy** to save a separate file. Studio can link matching resources and include missing artwork. It blocks a copy when a recorded hash conflicts or a required file with a recorded hash is absent.

**Use pack artwork anyway** offers a local **Art preview** when recorded PAKs differ. A killbind in `main.pak` and item restocks in `map.pak` can both change hashes. Studio lists every differing PAK and asks before substituting artwork. Preview art stays out of exports and substitute scripts stay out of analysis. Studio still requires matching hashes for automatic caching on game exit.

**Resource packs** lists regular and playback availability side by side for each mod. Hover over a row to see both paths. Modders can choose **Build resource pack from data folder** to make a local pack. **File → Embed artwork** accepts existing JSON artwork manifests.

## Art library

Open **Positions → Art library → Art**. The active tab determines what a single click can select, even when several objects overlap. If clicking does nothing, check **Settings → Appearance → Select artwork by clicking it in Positions**.

| Tab | What you can inspect |
| --- | --- |
| **Level → Scene** | Scenery, foreground pieces and other objects placed in the level |
| **Level → Sky** | The loaded sky and its individual shapes and sprites |
| **HUD → Screen** | Game interface, screen filters and the hand that points the way after a wave |
| **HUD → Pause menu** | Menu symbols and, with a new capture, the recorded menu placements |

- **Click** a sprite to select its row. **Shift-click** picks the shape inside it. **Double-click** selects the frontmost visible artwork across Level and HUD.
- **Placements** controls one instance and its children. **Symbols** controls every use of a shape or sprite. A symbol number belongs to its own movie, so the same number can mean different things in a level and in the HUD.
- **Disable all of this type** appears when you right-click a row. Tick it to hide every copy in the scene. Untick it to restore the group while keeping individually hidden copies hidden.
- **Sprites** and **Shapes** narrow the list. Search by name or ID, then use **Show matches**, **Hide matches** or **Reset visibility**.
- **Preview** lets you step, play, loop or scrub through a sprite’s frames while the recording stays paused. Use **Up** and **Down** to move between results.

For actual pause-menu playback, install the updated recorder and enable **Menus and HUD** before recording. Studio cannot recover a menu selection that the previous recorder skipped.

Choose **Enabled only** or **Disabled only** to take a snapshot of the matching checkboxes. This works in Art, Sounds, Raw fields and the Display and Inspect field lists. Tick or untick rows without losing your place. Click the current filter to refresh or **Show all** to clear the checkbox filter. Your search stays in place. **Up** and **Down** move in the most recently selected list.

In **Art → HUD → Screen**, untick **Player name tags** to hide all level-start names, shadows and arrows, or click a name or arrow and untick its player row. **Display → Guides → Entity labels** controls Studio’s own labels separately.

In **Art → HUD → Screen**, click the visible item wheel in the scene to select it. Untick its row to hide that wheel or untick **Item wheels** to hide them all. For pause menus, use **Art → HUD → Pause menu**. If an older recording contains no pause frames, you’ll need a new recording with the updated plugin.

## Display and hitboxes

Use the **Display** search field to find an option or attribute. New profiles show camera bounds, health bars and player inputs. **Display → Readouts → Player inputs** toggles the row above Positions. Studio keeps your saved choice.

- **Guides → Entity labels** has **Enable all**, **Disable all** and separate categories. Click a label to change its whole category. Expand a category to filter by recorded type. Counts show distinct instances over the whole recording. You can hide animal orb labels while keeping the orbs, their shadows and health bars visible.
- **Actors and items** separates players, enemies, bosses, allies, animal orbs, drops and inactive objects. **Animation and height** controls sprites, poses, facing, frame counters and the application of body height.
- **Combat and effects** separates shots, impacts, explosions, splash magic, magic jumps, auras, trails, dust and damage numbers. Expand **Splash magic** to hide one recorded type. Switch the category off and back on to select all types.
- **Scenery and HUD** controls the background, foreground, sky, vignettes, game HUD and menus. **HP telemetry overlay** shows internal health separately from the game’s own display.
- **Guides** includes entity labels, hitboxes, hurtbox targets, height guides and numbers, the world grid, origin, BSP lines, waypoints and camera bounds. Untick **Entity circles** to hide the black dots at ground level. Untick **Position markers** to hide the white selection circle. Studio’s **Off-screen arrows** start off and are separate from the game’s hand.
- **Attack hitboxes** (**H**) shows recorded checks. **Hitbox targets** (**Ctrl+H**) jumps between checks. Hitbox labels show verified ground ranges and omit unavailable depth values. A check alone does not establish that damage occurred. For a Refracted geyser with an unknown target range, Studio draws only the known width.
- **Hurtbox targets** marks a defender’s ground position at the check when captured. Older logs can show a uniquely matched tick sample in a different colour. Click the cross to inspect the check. Its size carries no collision information.
- **Overlays** previews line patterns, colours and fills. Choose another style in the same menu to edit several guides in sequence.
- In **Overlays → BSP lines**, select a numbered `n_type` to set its colour, opacity, width and line pattern. Studio lists the types found across the recording and any saved overrides. The playback packs contain types 1–5, 100, 101, 300, 400, 700, 701, 702, 1000 and 2000. Other numeric types appear automatically. **Base** applies to types without an override. **Reset this style** on a numbered type restores its link to **Base**. Use **Display → Guides → BSP lines** to show the lines.
- **Overlays → World hazards** controls fire, geysers, named trap zones and Industrial Castle hazards. Enable **Attack hitboxes** to display them. **Hazard zone · tick sample** outlines the recorded position of a recognised collision marker on that frame. It requires matching level artwork and a complete placement sample. In Industrial Castle (Vanilla level58 and BossR level77), Studio checks the level fingerprint and looks for the active collision handlers. It shows the spike floor area and the sloping electric wall between its live endpoints. Height, invincibility and script state can prevent damage inside a zone. Only recorded attack checks appear in **Hitbox targets**.

## Actors and attributes

Click a marker, label or **Entities** row. In **Inspect**, control rendering for that placement or every placement of its type. Re-enabling the type preserves individually hidden placements. **Inspect** shows the selected actor and, when recorded, the order of property changes within a tick.

- Under **Display → Label and table values**, expand **Targeting** and tick **Current prey**. When the recorded reference matches a player on that tick, Studio shows their name and slot. **Inspect** retains the raw prey reference.
- **AI role (derived)** interprets the recorded targeting fields using Vanilla rules. A mod may use different rules.
- In **Inspect**, **Visual height** accounts for the sprite’s offset and scale. `body_y` is the signed physics value from the recording. A dash means the value was unavailable.
- **Follow enemy** tracks an individual ID such as `#40`. **Follow slot** stays with a slot such as `E1` when another enemy takes it over.
- **Previous ID**, **Next ID** and **First tick** navigate between occupants. **Compare with** puts an earlier occupant’s last observed values beside the current ones. An equals sign marks equal readings. A dash means the value was unavailable.
- **Live values** keeps selected fields beside the action. Pin fields such as HP, `wander` or `magic_timer` to watch them change. **Graphs** shows trends over time.
- **Entities → Values** compares actors in a table. **Raw records** and the **Raw fields** checklist let you inspect the underlying readings.

## Analysis and diagnostics

Start with **Entire recording** for the full run. **Current scene** chooses the visit under the playhead. **Tick range** lets you choose a visit or set both endpoints, including the first and last ticks. **Whole context** selects all ticks on the active timeline. The range follows you between reports, graphs and scripts in that recording.

Where multiple gameplay sessions have results, Studio shows combined totals and individual breakdowns. Player slots and tick numbers can repeat between sessions. Graphs and custom scripts calculate each timeline independently. RNG coherence checks the shared generator in recording order before filtering the findings. Pauses have their own animation clock and do not add gameplay time.

Changing a range refreshes graphs and custom analysis after a brief pause. Use **Run** after editing code, and **Restore draft** to get back to your custom script after opening a preset. Copy buttons send the results to your clipboard for pasting into a spreadsheet or message.

| Tool | Question it helps answer |
| --- | --- |
| **Analysis** | How much damage, healing or DPS occurred in a scene or selected range? |
| **Analysis → Overjuggle** | Which hits landed on enemies already at zero HP? |
| **Critical hits**, **Item drops** and **Weapon stats** | Which outcomes and equipment values were recorded? |
| **Priority number**, **AI role** and **Current prey** | Which actor was the enemy targeting? How did its priority change? |
| **Inputs** | Which buttons were held, and which ones did the game actually check? |
| **AS calls** | Which ActionScript functions ran on the selected tick? |
| **RNG** and **RNG coherence** | Which random-number records are available, and is the sequence consistent? |
| **Session** and **Unscoped / stats** | What did the recorder capture? Which diagnostics or events sit outside gameplay snapshots? |
| **Custom analysis** | How can I apply my own analysis script to a recording? |

Use **Inspect details** on the timeline to pause and read the capture flags. A missing gameplay world can be normal while loading or viewing a menu. **Dropped frames** counts recorded ticks skipped on screen. Hover over the counter for details. A short recorded interval can coincide with an unfinished frame read, so the counts can overlap.

### MAIN and level scripts

Open a Log and select **Session** (under **More views** in narrow windows). Below **Contexts**, expand **SWF code**. **Recording** shows the original frame of each identified gameplay block. **Artwork** marks archives supplied by artwork. Expand a movie to compare its hashes. **AS calls** shows which functions Studio observed on a particular tick.

Since 0.9.7, the recorder and matching helper save one complete DoAction block from the main timeline of each version of MAIN and each loaded scene, including modified PAKs. MAIN usually declares `f_SetMainfp` on frame 2. Levels usually declare `f_Main` on frame 1, though some mods use frame 2. The helper follows those declarations across frames and skips nested sprites.

A gap labelled `gameplay_block_not_found` means the helper couldn’t identify a single gameplay block. Missing files, a missing helper, timeouts and size limits can also leave gaps. Recorded code takes priority over preview artwork.

For an older Log or a missing archive, try **File → Auto artwork** on the full Log with the exact PAKs used when recording. A hash alone cannot restore missing bytecode. If the code is only in an artwork copy, use that file as the input below.

Select **Export SWF code…** and choose a destination. Studio creates a new `SWF-code` folder there, adding a number if that name is taken. The export includes the recorded and artwork archives shown in this panel. Check mod permissions before sharing.

To export directly from a file, run this command from the installed Studio folder. Choose a new output folder.

```powershell
.\castle-telemetry-studio.exe export-code "run.cctlog" --output "run-code"
```

In `index.json`, find the movie and look up `gameplay_doaction`. It names the file containing that block’s original bytecode, such as `0000-gameplay.bin`. If Studio can’t identify a unique block in an older archive, the field is `null` and the numbered `.ctactions` file still holds the full archive. Studio never runs or decompiles the bytecode.

## Music and sound effects

Turn on **Sound playback** in **Sounds**. The main view lists the current tick’s requests in order. **Art library → Sounds** lets you browse the scene, tick or whole context and filter music separately from effects.

- Select a sound and use **Up** or **Down** while paused to preview nearby sounds. **Preview once** works even when the sound is muted.
- Untick a sound to mute that exact asset across recordings. **All** applies to the filtered list. Clear the filters first to change the entire list.
- Enable **Match speed and pitch** to hear slower playback at a lower pitch and faster playback at a higher pitch. With it off, sound mutes above 1×. Previews stay at 1×.
- **Go to music start** jumps to the original cue. **Restart music mid-level** is off by default. If enabled, starting or resuming mid-song replays the active loop from its beginning. The recording contains no exact audio position.

## Recording rules

Open **File → Recording settings (INI)** with or without a log. Check the selected game folder. Choose a profile, review the changes, then save the INI. Changes take effect the next time the game starts.

**Log** is the default. It keeps random number draws, actor attributes and the order of observed changes inside each tick. Logs usually take more space, but you can export a smaller Demo from a Log later.

**Demos are a work in progress.** Some characters, animations and effects may look wrong or be missing during playback. The **Demo** preset preserves individual event timestamps and saves selected actor values at the end of each tick. It keeps evidence for combat, weapons, hitboxes, enemy slot reuse and inherited movement. It records resistances, prey, target positions, wandering, movement, inputs, player names, HUD, pause screens, animations, moving parts, scenery, orbs, projectiles, drops, sound cues and all effect types. You can customise the field list. RNG draws, combo and magic unlock arrays and ordered writes are off in this profile. Critical hits remain visible but probability checks and RNG coherence require RNG evidence.

**Reduced Demo** records the same events and actor fields as Demo. It can omit individual timestamps for drawing updates, function calls, camera samples and player names. It preserves the tick timeline, timestamps for inputs, sounds and actors, and call durations. Use Demo or Log if you need to inspect the exact timing of those events.

Use **Studio 0.9.7 or newer** to inspect recorded scripts or open copies with newly linked artwork. Standard compression and Demos require at least Studio 0.9.2. **Use Studio 0.9.9 or newer for Logs saved with maximum compression.** Pack-linked copies that use the new Frost King teleport frames require Studio 0.9.5 or newer. Logs written directly by the recorder keep their previous compatibility. Studio still reads older compressed copies. When compressing a Log or Demo, Studio can reuse earlier drawings and store just the changes in animation and placement. It checks the reconstructed bytes. The recording supplies the placement data and matching packs supply the artwork.

If you have a Demo with embedded artwork, **Export → Compact copy** can replace matching artwork with references to verified pack resources. Recipients need the same packs. Studio leaves the original file in place.

To inspect spawn order from a source checkout, install Python’s zstandard module with `python -m pip install zstandard`. Then run `python build-dependencies/enemy_spawns.py recording.cctlog s2_level9`. Add `--context 10 --visit 37` to focus on one visit. The report distinguishes a recorded spawn call from an enemy first seen in a snapshot.

- **Standard rules** lets you search settings by description or INI key. To disable logging, untick **Enable recording** and select **Save INI**. Existing logs remain available.
- **Custom rules** lets you choose fields and functions from the Vanilla reference or current recording, or type a mod-specific name. For example, add `wander_timer` to `properties` or `f_EnemyWalk` to `trace_functions`. You can select up to 24 properties and 16 functions.
- **INI preview** shows the proposed file. **Default INI** shows the commented example. Expand **Differences from defaults** to compare your changes. **Save as** writes a separate file.
- **Paranoid mode** collects more script detail and can increase file size and slow the game. Check names, private text and script data before sharing.

## Sharing and recovery

### Make a Demo from an existing run

Open a finished Log and choose **Export → Save as Demo…** or **Save as Reduced Demo…**. To keep a single fight, choose **Export selection**, move the two handles to the first and last ticks and select either Demo option in the selection bar. The endpoints are inclusive. A selection keeps its original tick numbers and the actor state needed at the cut.

Save the copy with a `.cctdemo` extension. Logs use `.cctlog`. Studio keeps the original and leaves it open. The copy uses the Demo field list, drops RNG and intermediate property writes, and reuses matching resource packs. Names and recorded text can still be present. Keep the original for detailed analysis. You cannot convert a Demo back into a Log. Use **Recover** first if a recording was interrupted.

From a terminal you can add up to seven extra fields. The optional range requires a context and both endpoints. Run these commands in the Studio installation folder. For the portable ZIP, use its versioned executable name.

```powershell
.\castle-telemetry-studio.exe save-demo run.cctlog -o run.cctdemo
.\castle-telemetry-studio.exe save-demo run.cctlog --compact-timing -o run-reduced.cctdemo
.\castle-telemetry-studio.exe save-demo run.cctlog --context 10 --first 6000 --last 6200 --fields agility,defense -o fight.cctdemo
```

| Goal | What to use |
| --- | --- |
| Reduce a file while keeping every recorded value | **Export → Save compressed copy…** saves a separate Log or Demo with all gameplay records, exact timings, RNG draws and embedded artwork. Use **Studio 0.9.7 or newer** to inspect recorded scripts or open copies with newly linked artwork. |
| Compress a Log further | **Export → Save with maximum compression…** tries stronger lossless compression. Allow extra time and ask recipients to use Studio 0.9.9 or newer. |
| Reduce the size of recorded scripts | Choose **Save with linked code…** under **Export** for a complete Log or **Export selection** for a clip. Recipients need the matching mod or Vanilla playback packs to read linked scripts. |
| Share a run with people who have matching playback packs | Send the original `.cctlog`. The local cache stays on your PC. |
| Share with someone who lacks your art packs | **Resource packs → Save self-contained copy** embeds the art. Sounds still require regular packs. |
| Reduce an older art copy | **Resource packs → Save smaller copy** replaces identical resources with pack links. Share the list of required packs. |
| Save only a fight | **Export selection** (**Ctrl+E**) opens two timeline handles. Drag them, type ticks or use **Set here**. **Save selection** keeps both endpoints and the original tick numbers. |
| Meet a file size limit | **Export → Split for sharing** lets you edit the limit in MiB and preview the part count. The default is **20 MiB** (20,971,520 bytes) per part, including its 128-byte header. Updates and repairs preserve custom limits. The command-line `split --limit` option takes bytes. Keep every part together and open any one. |
| Inspect the underlying data | **Export original streams** writes the recording streams to a new folder. **Compact copy** reduces redundant timing records in auxiliary contexts. |
| Recover an interrupted run | Close the game. Use **File → Recover log** to save a separate copy through the last recoverable tick. |

Use Studio 1.0.0 or newer for mod links and 0.9.9 or newer for Vanilla links. Recipients without the matching playback packs can still play the Log but cannot read the linked scripts. To avoid adding links, choose **Save with maximum compression…** or **Save selection**. Keep the original Log.

A recording can include player names, text and private mod code. Check permissions before sharing. Compression and splitting preserve captured scripts. A Log selection keeps the recorded gameplay blocks for MAIN and the selected scenes, including multiple recorded versions. Demo exports omit the recorder’s script events, but artwork can still include scripts. Check **Session → SWF code** on the file you plan to send.

## Settings and storage

In any open dropdown, use **Up** and **Down** to browse. The list scrolls to keep the highlight visible. Press **Enter** to select the highlighted option or **Escape** to dismiss the list. Your selection in the list behind the dropdown stays in place.

Use **Default** beside a setting to restore just that value. Open **Settings → Appearance → Presets**. There are 65 built-in choices. **Dark** and **Light** come first, followed by the other palettes in alphabetical order. Choose **Green Knight** for deep green panels and a bright green helmet, or **Lethal** for white text on burgundy panels with a rose timeline. This list stays open after you choose a preset so you can try several in a row. Changing a colour adds **(modified)** to the preset name. **Revert** beside a colour restores that colour from the selected preset. **Revert** beside the preset and **Reset colours** both restore all eight colours and clear the marker. Click outside the list or press **Escape** to keep the last selection and close the list.

**Intelligent randomise** can generate light or dark palettes from any preset. It checks text contrast against panels, windows, buttons and selected rows. Timeline labels adapt to each segment. **Reset colours** restores the starting preset. Studio asks Windows to refresh the taskbar icon and the icons for registered .cctlog, .cctdemo and .cctpart files when you change the accent or panel colour. This leaves your default app choices unchanged.

Use **Undo** in Settings or press **Ctrl+Z** to reverse up to 48 recent Studio settings changes, including colour and shortcut edits. The history lasts until Studio closes. It cannot restore deleted files or change a saved recorder INI.

- **Appearance** controls the theme, individual colours, UI scale, compact spacing, panel visibility and Art library width. A swatch’s **Revert** uses the selected preset.
- **Show Studio in Windows Search** under **Settings → Shortcuts** adds a Start menu shortcut for your Windows account. The built-in updater points it to the new executable after installation.
- **Shortcuts** lets you reassign controls and bind individual display options.
- **Sharing** exports and imports Studio settings as a JSON profile. Profiles can include pinned fields, filters, overlays, colours and shortcuts. Recordings, artwork and the recorder INI stay separate.
- **Recordings** controls reopening the previous log, caching artwork on game exit, reusing the cache and prompting for missing artwork. The cache holds up to **512 MiB** for up to **30 days**.
- Drag the edge or corner of the settings window to resize it.

**Clear artwork cache** frees space while preserving recordings, installed packs and open tabs. **Clear telemetry logs** permanently deletes every file and subfolder inside the selected `telemetry-logs` folder, including unrelated files. Check the path, back up what you need and close the game first. Both controls require a two-second hold.

## Updates

In **Check for updates**, the Studio and Castle Crashers startup checks are independent and both are off by default. Open Studio 0.7.9 or later once with **Check when Castle Crashers starts** ticked to register its location. The helper can check while Studio is closed or recording is disabled.

**Windows launch issue** — [An unconfirmed report](https://github.com/JunkSphere/castle-telemetry/issues/2) describes Castle Crashers exiting before any prompt when Studio is open and an update is available. If this happens, try opening **Resource packs → Check for updates** in Studio and unticking **Check when Castle Crashers starts** before launching the game again.

When the Studio startup check is enabled, hover over **Studio updates** to see progress or the result. A tick means you are up to date. Select **!** to review a failed check and retry. Available updates open for review.

With both game plugins on version 0.7.9 or later, the helper can offer to close the game normally and open a verified copy of Studio for review. Choose **No** to keep playing. Earlier helpers only show a notice. The helper uses Windows Explorer to open Studio separately from the Steam game session. If it cannot verify Studio or reach the desktop, use **Check for updates** in Studio.

If you installed Studio alone, run Setup for your current version and choose **Add the recorder and helper (resets the recorder INI)**. Select the folder containing `castle.exe`. Setup creates `plugins` and offers to install the loader if `dinput8.dll` is missing. Once recording is installed, **Update game plugins** is ticked by default. Untick it to update Studio and its official packs while keeping your current game plugins and saved game path.

In Studio 0.9.0 through 0.9.3, choose **Download and run Setup** to upgrade to the latest stable version. Studio verifies the installer before opening it. If you skip the game plugins during this upgrade, run Setup to migrate them before their first in-app update.

In Studio 0.9.4 and later, choose **Download and install** for [in-app updates](START_HERE.md#windows-updates). Both installed and portable copies verify the changed files from the release ZIP. If partial downloads are unavailable, Studio checks the entire ZIP. You can keep backups for manual recovery and check again to restore missing official packs. Leave **Update game plugins** ticked for script capture and automatic helper shutdown.

When upgrading from 0.9.4–0.9.6, check for a **Castle Telemetry updates** window and let any artwork jobs finish. If Castle Crashers is closed and an older artwork helper is stuck, you may need to end that helper once in **Task Manager → Details** and retry.

# Castle Telemetry feature guide

Use Studio to replay a fight, check a hit or share a clip. You can open recordings without installing Castle Crashers. To record a new run, [install the recorder and helper](START_HERE.md) alongside the game.

This guide covers [Castle Telemetry 1.1.5 for Windows](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.1.5). See the [changelog](CHANGELOG.md) for earlier versions or the [desktop preview guide](https://github.com/JunkSphere/castle-telemetry/blob/main/docs/desktop-preview.md) for Linux and macOS.

| Task | Where to start |
| --- | --- |
| Record a session | [Choose a Log, Demo or Reduced Demo](#recording-rules) |
| Find a fight | [Open a recording](#recordings-and-tabs) · [Play, step and zoom](#playback-and-camera) |
| Watch playback beside a table | [Side-by-side views](#side-by-side-views) |
| Check what hit a player | [Hitboxes and targets](#display-and-hitboxes) · [Actors and attributes](#actors-and-attributes) |
| Compare damage, inputs or RNG | [Analysis and diagnostics](#analysis-and-diagnostics) · [MAIN and level scripts](#main-and-level-scripts) |
| Load or hide artwork | [Resource packs and versions](#artwork-and-resource-packs) · [Art library](#art-library) |
| Listen to a track or mute an effect | [Music and sound effects](#music-and-sound-effects) |
| Share a clip or rescue a recording | [Export and recovery](#sharing-and-recovery) · [Linked code](#linked-code) · [Split files](#split-files) |
| Customise or maintain Studio | [Settings and storage](#settings-and-storage) · [Updates](#updates) |

## Recordings and tabs

Once the recorder is installed, play normally. Studio can stay closed. By default, the recorder saves sessions in `CastleCrashers\telemetry-logs`.

The recorder uses UTC filenames such as `19-18-55_29-12-2026.cctlog`. A second recording with the same name gets `-2` before the extension. The session header keeps the process ID, start time and high-resolution clock data.

1. Choose **File → Manage recordings…** (**Ctrl+O**). Search by name or date, or filter by file type. The list shows session times in UTC, file size, artwork status and the estimated mod.
2. Use **Up** and **Down** to highlight a recording and press **Enter**. Choose **Folder…** to search another directory or **File Explorer…** to browse on Windows. You can also drop a file into Studio.
3. To compare runs, open a second recording with **+**. Each tab remembers its position, zoom and selected actor. Switching tabs pauses playback. Close unused tabs to free memory.

After compression, **Manage recordings…** selects the new copy on your next visit. Copies sort by the original session time. Use **Compressed** for files with Studio’s suggested `-compressed`, `-max` or `-linked` suffix, or search **All** by filename. Hover over a row for details about pending times and mod estimates.

In **Manage recordings…** (**Ctrl+O**), select a Log, Demo or any part of a complete split set. Choose **Export…** for whole-file options such as compression, Demo conversion and original streams. Studio shows the options available for that recording. **Split for sharing…** and **Extract for playback…** are also available directly. Your current tab and playback position stay the same. For a clip, use **Ctrl+E** on an open timeline or [enter the range directly](#sharing-and-recovery) in **Manage recordings…**.

Choose a Log in **Manage recordings…** and select **Rename…** to set, edit or clear its local display name. You can search by either name. The original filename stays visible and all parts of a split Log share one name. The first time you open a Log, enter a name or choose **Skip**. Studio remembers your choice. To turn off these prompts, go to **Settings → Recordings**. Local names stay on this computer and are excluded from shared profiles and exports. A moved file keeps its name. A new export can have its own name.

Choose **Open original** to skip cached artwork and its prompt, or to compare the original with an artwork copy. Each loading tab shows its progress. You can switch tabs while a file loads. **Cancel** stops the current operation. Cancelling artwork preparation leaves the recording open.

| Default control | Action |
| --- | --- |
| Ctrl+O | Manage recordings |
| Ctrl+Tab or Ctrl+Shift+Tab | Switch to the next or previous recording |
| Ctrl+W | Close the current recording |
| Ctrl+1, Ctrl+2, Ctrl+3 or Ctrl+4 | Switch to Positions, Entities, AS calls or RNG |
| Ctrl+B | Show or hide the display sidebar |
| Ctrl+L | Show or hide the Art library |
| Ctrl+Comma | Open Settings |
| F1 | Open Help |

## Side-by-side views

With **Positions** playing in the centre, choose **Views → RNG** in the left panel. The RNG panel follows the current tick. Click the parent call of a roll to see it in **AS calls**.

Each side has its own **Views** menu with the full list of views. When a side is closed, use **Left** or **Right** in the tab bar to open its list and choose a view.

- To compare actors, choose **Views → Entities** in the right panel. Select a row to highlight the actor in the scene, or select an actor to highlight its row. Both views follow the same tick as you play, step or seek.
- **⇄** marks the view on the opposite side. Hover for an explanation. Choose that view to swap the panels. For example, with **RNG** on the left and **Entities** on the right, choosing **Entities** on the left moves **RNG** to the right.
- Drag a divider to resize a panel. Choose **Close** on either side to hide it. To bring a view back to the centre, choose its tab.

Links use a view where it’s already open. For a closed view, set **Auto**, **Left** or **Right** under **Settings → Appearance → Panels**. For example, set **Session** to **Right** so clicking the recording type opens **Session** beside playback. Choose **View → Reset layout** to restore the original layout.

## Playback and camera

In **Positions**, click the timeline or choose **Scene visit** to return to a particular visit to a map or level. Pause with **Space**, then tap **Left** or **Right** to inspect one tick at a time.

Press **Shift + Left** or **Shift + Right** to jump five seconds. Add **Ctrl** to jump 5% of the current timeline instead. Change either distance or reassign the keys in **Settings → Shortcuts**. Jumps use recorded time, stop at either end and preserve the play or pause state.

Castle Crashers runs at 30 simulation ticks per second. Studio follows recorded timestamps and rebuilds the scene from recorded states and events. It cannot infer missing inputs. If visual details are missing, Studio may use fallback art or draw objects in a different order. Each game context has its own timeline.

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
| G | Toggle full screen for the Studio window |
| F | Toggle full screen playback with your current overlays |
| Esc | Exit full screen |

- **Fit camera** follows the recorded view and clips the scene to its bounds. Margins preserve the aspect ratio. Click it again, drag or zoom to leave this view.
- **Follow camera** tracks the action while keeping your zoom. **Fit all entities** shows how far apart the actors are. **Fit level** frames the level artwork.
- **Gameplay only** hides Studio’s annotations without moving the camera or hiding the game’s HUD. Switch it off to restore your choices.
- **Screen shake** applies the camera rotation recorded by the game. Turn it off for a steadier view.

## Artwork and resource packs

In artwork with several groups of shapes, Studio draws each group’s fills and then its outlines before starting the next group. This lets later artwork cover earlier outlines, including the green square that could appear over Medusa’s eye.

Keep **both Vanilla packs** installed alongside the packs for your mod. The Windows installer and ZIP include a regular pack and a playback pack for each of the nine editions below. Mod packs reuse resources from Vanilla.

- **Regular packs** provide sound effects, music, reference data for analysis and resources for older artwork copies.
- **Playback packs** provide the movies, fonts and text for reconstructing the scene. They can also supply the original scripts for [linked code](#linked-code).

| Edition | Included version |
| --- | --- |
| Vanilla | 3.3 |
| BossR | 2.0 |
| Chaos Unleashed | 4.0.7.4 |
| Crusades | 2.1 |
| Industrial Prince Mod | 5.1.5 |
| Locked Level 1 | 1.1 |
| Refracted | 1.2.4 |
| Troll Mod | 5.1.2 |
| Vanilla+ | 2.6.6.2 |

Open **Resource packs** to check both packs for an edition. Hover over a row to see the file paths. By default, Studio looks in `resource_packs` beside its executable. Studio also recognises playback packs in the older `resource_packs/playback` subfolder. If an official pack is missing, [check for updates](#updates) to restore it.

**Troll Mod 5.1.2** recordings can use either of two verified maps. Studio 1.1.1 includes the original and corrected `map.pak` in one playback pack and chooses by the recording’s fingerprint. If an earlier Studio version flagged your map, [update Studio and its packs](#updates) and reopen the recording. Other edits still require a matching source or your approval to preview substitute artwork.

### Find matching artwork

Studio checks recorded file fingerprints before choosing artwork. An estimated mod name alone cannot confirm a match.

1. Open the original `.cctlog`. Studio reuses valid cached art. Choose **Cache artwork now** when prompted to prepare missing art.
2. To start without art, choose **Continue without artwork**. Use **File → Auto artwork** later. **Open artwork copy** opens a matching older `-art.cctlog` when available.
3. If no installed set matches, choose the game’s `data` folder for that run and select **Check PAK hashes**. Review any files matched only by name, especially for older Logs.
4. Choose **Use this folder and build copy** to save a separate file. Studio can link matching resources and include missing artwork. It blocks a copy when a recorded hash conflicts or a required file with a recorded hash is absent.

If the recorded game data files (PAKs) differ, **Use pack artwork anyway** lets you preview a substitute locally. Even small edits such as item restocks in `map.pak` can change file fingerprints. Studio lists every differing PAK and asks before substituting artwork. Preview art stays out of exports and substitute scripts stay out of analysis.

Modders can choose **Resource packs → Build resource pack from data folder…** to make a local pack. **File → Embed artwork…** accepts existing JSON artwork manifests.

### Prepare artwork on game exit

With both game plugins on 0.7.9 or later, tick **Settings → Recordings → Cache artwork when the game closes**. This is off by default. The default cache folder is `%LOCALAPPDATA%\CastleTelemetryStudio\artwork-cache`. You can change it under **Settings → Recordings**.

After a normal exit, the helper prepares artwork for completed recordings, even with Studio closed. It uses matching packs and leaves the original Log unchanged. If it cannot verify a match, Studio can prompt you when you open the Log.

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

Choose **Enabled only** or **Disabled only** to take a snapshot of the matching checkboxes. This works in Art, Sounds, Raw fields and the Display and Inspect field lists. Tick or untick rows without losing your place. Click the current filter to refresh or **Show all** to clear the checkbox filter. Your search stays in place. **Up** and **Down** move in the most recently selected list.

### Hide specific HUD elements

- **Art → HUD → Screen → Player name tags** hides all level-start names, shadows and arrows when unticked. To hide just one, click its name or arrow and untick that player’s row. **Display → Guides → Entity labels** controls Studio’s own labels separately.
- In **Art → HUD → Screen**, click a visible item wheel, then untick its row. Untick **Item wheels** to hide them all.
- **Art → HUD → Pause menu** lists symbols from a matching pack even in older recordings. To replay menu selections, the recorder needs to capture the pause frames. Enable **Menus and HUD** in [Recording settings](#recording-rules) before starting the game.

## Display and hitboxes

### Check a hit

1. Pause near the hit and press **H** to show **Attack hitboxes**.
2. Press **Ctrl+H** to open **Hitbox targets** and jump between recorded attack checks. A check alone does not establish that damage occurred.
3. Select the defender in [Inspect](#actors-and-attributes) to review HP changes, or open [Analysis](#analysis-and-diagnostics) to see damage for the selected range.

**Hurtbox targets** marks the defender’s ground position at the check when captured. Older Logs can show a uniquely matched tick sample in a different colour. Click the cross to inspect the check. Its size carries no collision information.

Hitboxes show attack names and verified ranges. Untick **Display → Guides → Hitbox labels** to leave just the boxes visible. For a Refracted geyser with an unknown target range, Studio shows only the known width.

### Projectile contacts

With recorder 1.0.10 or later, choose **Log**. Open **File → Recording settings (INI)… → Standard rules → Gameplay** and tick **Attack checks and hitboxes** and **Record projectile contacts**. Select **Save INI** and restart the game. The new option is off by default.

Press **Ctrl+H** in a new Log. Under each `f_ProjectileHit` check, follow the projectile UID and each recorded actor in order. On a boomerang’s return, a second check can show another contact with the same actor. The check’s return value is separate from the recipient. A true check can still show an unknown target. A block or stun can occur with no HP loss. A `damage_call` records an attempt to apply damage. Check the HP measurements for the amount.

Expand **Inspect recorded conditions** to see the positions and dimensions available at the check. The recorder keeps the first 16 contacts per check and counts any additional contacts. A Log selection preserves this detail. Both Demo formats omit it. Older Logs continue to show the original check without the new rows.

### Choose what to display

Use the **Display** search field to find an option or attribute. New profiles show camera bounds, health bars and player inputs. **Display → Readouts → Player inputs** shows each player’s inputs on a separate row above Positions. Long combinations wrap in narrow windows. Hover over a row to read the full list. Studio keeps your saved choice.

- **Display → Guides → Entity labels → Steady labels** keeps labels in place where possible during playback and single-tick steps. The values and connecting lines still follow each tick. Studio starts a fresh layout after a large jump or a change of scene. Turn off **Steady labels** to recalculate positions from scratch on every tick.
- Adjust **Label size** from 50% to 200% with the slider, the **−** and **+** buttons or **Alt + scroll** over the scene. You can assign keys in **Settings → Shortcuts → Camera**. Resizing affects the text and boxes together and leaves camera zoom unchanged.
- In **Display → Guides**, tick or untick **Entity labels** to show or hide your chosen labels without expanding the list. Use the arrow beside the checkbox to access **Enable all**, **Disable all** and individual categories. Click a label to change its whole category. Expand a category to filter by recorded type. Counts show distinct instances over the whole recording. You can hide animal orb labels while keeping the orbs, their shadows and health bars visible.
- **Actors and items** separates players, enemies, bosses, allies, animal orbs, drops and inactive objects. **Animation and height** controls sprites, poses, facing, frame counters and the application of body height.
- **Combat and effects** separates shots, impacts, explosions, splash magic, magic jumps, auras, trails, dust and damage numbers. Expand **Splash magic** to hide one recorded type. Switch the category off and back on to select all types.
- **Scenery and HUD** controls the background, foreground, sky, vignettes, game HUD and menus. **HP telemetry overlay** shows internal health separately from the game’s own display.
- **Guides** includes entity labels, hitboxes, hurtbox targets, height guides and numbers, the world grid, origin, BSP lines, waypoints and camera bounds. Height guides draw over the other overlays. Untick **Entity circles** to hide the black dots at ground level. Untick **Position markers** to hide the white selection circle. Studio’s **Off-screen arrows** start off and are separate from the game’s hand.

### Customise overlays and hazards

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

The **At 0 HP** total uses matched damage numbers for enemies already at zero before the hit. It excludes the finishing hit. In Studio 1.0.0, **Overjuggle** replaces **Damage at 0 HP** in the report list and custom analysis presets. The calculation is unchanged.

### Clip tracing

To check what ran before an actor changed frames, choose **Log** and open **File → Recording settings (INI)… → Standard rules → Gameplay**. Set **Player slot for clip tracing** or **Enemy slot for clip tracing** to a slot starting at 1. Leave the other selector at 0. Enable **Attributes → Changes within each tick** to link tracked actor property changes. Save the INI, restart the game and record a short session. Both selectors default to 0. Demos omit clip traces.

In **Raw records**, find `clip_trace` for the tick. Combine pages in `first` order. Compare `begin` and `end` to see which calls were nested. Check the clip’s `cookie` when a replacement uses the same depth.

The recorder grows the clip buffer as needed and reuses it on later ticks. In the session header, `clip_limit=0` indicates dynamic storage. Earlier Logs with `clip_limit=128` kept up to 128 observations per tick. Each page holds up to 12 observations. A positive `trace_omitted` or a missing page means the trace for that tick is incomplete.

A named `onEnterFrame` call can appear when the recorder sees the dispatch. A frame change alone cannot tell you whether an anonymous timeline callback ran or was skipped. A child clip’s own counter write also falls outside the tracked actor properties. See the [Log format](castle-telemetry/docs/LOG_FORMAT.md#clip-order-in-detailed-logs) for the evidence each entry provides.

### Movement requests

With recorder 1.0.9 or later, choose **Log** and open **File → Recording settings (INI)… → Standard rules → Gameplay**. Tick **Record movement requests and results** (`movement_trace=1`), select **Save INI** and restart the game.

Open **Entities**, search for `movement_trace` and expand the row. Follow one UID in `ordinal` order. Compare the requested step (`dx`, `dy`) with the difference between the start and end positions. For example, a request for −2 in lane Y might move an actor from 101 to 100. On the next tick the same request might leave Y at 100 while X continues to change. A later request for +2 can move the actor away to 102. The game handles the two axes separately. Body height has its own before and after values.

**Raw records** shows nested requests and any recorded wall, ground or screen checks. A check by itself may not explain why a step stopped. The cause stays `unknown` without enough evidence. Each gameplay context keeps up to 32 requests per tick and reports any excess in `trace_omitted`. Scripts that bypass the observed movement functions may have no request row.

### Random call sites

In the same **Gameplay** settings, enable **Random number generation (RNG)** and **Record random(n) call sites** (`rng_sites=1`). Save the INI and restart the game. In **RNG → Calls**, look for the function name or code fingerprint, the byte offset when available and the actor UID. Search for the function or UID to narrow the list. **Raw records** shows the evidence alongside the roll.

A verified root Scene receiver appears as `global`. An unresolved receiver appears as `unknown`. A character passed to a function as an argument may be different from the receiver. Studio matches the `rng_site` row to the roll by RNG call ID, even when two calls have the same time and arguments or a call uses zero draws. A question mark after an offset marks a candidate based on the instruction cursor. An offset can be missing when several instructions could match.

Use recorder 1.1.0 or later for actor arguments. A [live test with 1.0.10](https://github.com/JunkSphere/castle-telemetry/issues/18#issuecomment-8108837275) showed that it could miss all actor arguments, even for named global calls. For example, two `f_EnemyMagicClock` calls in one tick might show `global · arg[0] UID 51` and `global · arg[0] UID 52`. The scene received both calls. Each passed a different enemy as the first argument. Search for `arg[0] UID 52` to follow that enemy in the first argument slot. Studio lists each verified actor among the first eight arguments. A missing label means the recorder has no verified actor for that slot. You can leave full function tracing off.

If an argument is missing, check **RNG → Calls** for an `args` label. For example, `snapshot_rejected` means the recorder could not verify an actor at entry, `depth_mismatch` means it could not confirm the invocation and `actor_changed` means the original actor identity could no longer be verified at the roll. For `partial`, only some captured identities were still valid. Expand **Raw records** for the slot masks and the verification method. See [argument diagnostics](castle-telemetry/docs/LOG_FORMAT.md#rng-argument-diagnostics).

Both traces start off. Enabling them can increase recording size and CPU use. A Log selection preserves the traces for the selected ticks. Demo and Reduced Demo exports omit them. See the [Log format](castle-telemetry/docs/LOG_FORMAT.md) for the recorded fields.

### Ordered input checks

When the game checks the same button several times in one tick, the summary can show both pressed and released. To see which result came first, update the recorder to 1.0.8 or later, choose **Log** and open **File → Recording settings (INI)… → Standard rules → Gameplay**. Tick **Record input checks in order** (`ordered_inputs=1`), select **Save INI** and restart the game. The option starts off and is unavailable when recording a Demo.

Open **Inputs → Raw button codes, checks and player names** on the tick you want to inspect. The `key_queries` record lists the first 128 checks in `query_trace`. Each entry gives the order, binding code and result. A missing reading is `null`. The player slot and actor ID appear only when the binding identifies one player. If the game makes more than 128 checks, `trace_omitted` gives the number left out. The existing summary still covers the entire tick.

### Health changes and potion use

Leave **Damage and healing** on under **Standard rules → Gameplay** when recording a detailed Log with the updated recorder. A player can take a hit and heal before a tick ends. Check the individual damage and healing calls in **AS calls** for that tick, even if the player ends it with the same HP.

Where the game supplies the data, the Log associates each event with the player slot, actor ID, HP before and after, potions remaining and potions used. It identifies the source actor or item when known. An attempted heal at full HP can leave health unchanged. A change in inventory during a scene transition alone does not establish that a potion was used. If the evidence is incomplete, the cause remains unknown.

For Troll Mod and Crusades, the [health event](castle-telemetry/docs/LOG_FORMAT.md#damage-healing-and-potions-in-detailed-logs) keeps the mod’s own `potionsUsed` values when available. A separate `observed_potion_uses` count covers only the confirmed uses the recorder saw for that actor, including in vanilla.

### Multiplayer ping

Update the game plugins to 1.0.7 or later before recording an online session. Open **Inputs** or choose **Views → Inputs** beside **Positions** to see the ping recorded for each active player at the displayed tick. Names are optional. Older recordings have no ping readings.

A remote value is the game’s smoothed round-trip time in milliseconds from the recording computer to that player’s computer. Players sharing one remote computer can have identical readings. **Local** marks everyone playing on the recording computer. The game normally reports **0 ms** for those slots because there is no network trip. To see the recorder’s ping from another computer, use a recording made there.

**Unavailable** means Studio has no valid reading for that player on this tick. It never carries an earlier value forward. The recorder uses the game’s own values, including any overrides made by other plug-ins. It runs without a separate ping plug-in and sends no extra traffic.

### Choose a mod for analysis

Open **Mod** to review the detected edition. Select an installed pack to compare recorded values with its rules. Changing the reference leaves the original recording and artwork unchanged. Choose **Auto-detect mod** to restore automatic detection.

Studio remembers the installed pack locally for Logs with the same set of movie names and PAK fingerprints. Duplicate entries and their order do not matter. Studio ignores the choice if the pack is missing. **Auto-detect mod** clears it. This choice also applies to [linked exports](#linked-code).

### Diagnose missing or skipped ticks

Use **Inspect details** on the timeline to pause and check the capture flags. A missing gameplay world can be normal while loading or viewing a menu.

At 1× speed, hover over **Dropped frames**. The panel distinguishes missing tick numbers in the recording from recorded ticks Studio skipped on screen. It compares up to 240 intervals in the current scene, including time spent decoding and updating the interface. Changing scenes or toggling the HUD list starts a new sample. A short interval and an unfinished frame read can coincide, so the counts can overlap.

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

Open **Sounds** to see the requests at the current tick in the order the game made them. Volume runs from 0 (silent) to 1 (full). Pan runs from −1 (left) through 0 (centre) to +1 (right).

On Windows, enable **Sound playback** and install the matching [regular packs](#artwork-and-resource-packs). Sound playback is off by default. The Linux and macOS previews let you inspect requests but have no audio output.

### Why is the music silent after I jump ahead?

The recording tells Studio when the game started a track. It doesn’t say how far into the song to resume. By default, Studio waits for the next recorded music cue. Sound effects can still play in the meantime.

| To hear the music… | What to do |
| --- | --- |
| From the tick where the game started it | Choose **Go to music start** when available, then press **Space**. |
| From your current tick | Enable **Restart music mid-level**, then resume playback. The active loop starts from the beginning. |
| While playing faster than 1× | Enable **Match speed and pitch**. Otherwise Studio mutes music and effects above 1×. |

### Find or mute a sound

In **Art library → Sounds**, filter by scene, tick or context. You can also separate music from effects.

- While paused, select a sound and use **Up** or **Down** to preview nearby sounds. **Preview once** works even for muted sounds. Previews always play at 1×.
- Untick a sound to mute that asset across recordings. **All** applies to the filtered list. Clear the filters first to change the whole list.
- **Match speed and pitch** lowers pitch during slow playback and raises it during fast playback.

## Recording rules

On Windows, open **File → Recording settings (INI)…** with or without a recording. Check the game folder, choose a preset and review the changes. Select **Save INI** to apply them the next time you start Castle Crashers.

| Preset | Best for | What it records |
| --- | --- | --- |
| **Log** (default) | Detailed analysis or a run you might revisit | Random number draws, actor attributes and the order of observed changes within each tick |
| **Demo** | Playback with individual event timestamps | Selected actor values at the end of each tick, without RNG draws or intermediate property changes |
| **Reduced Demo** | Smaller playback files | The same events and actor fields as Demo, with some timestamps omitted for drawing, camera, player names and function calls |

**Keep a Log if you might need the detail later.** You can [export a Demo from a Log](#make-a-demo-from-an-existing-run). A Demo cannot restore the omitted information. Both Demo presets are works in progress. Some characters, effects or animations may look wrong or be missing.

Both Demo presets keep tick timing, timestamps for inputs, sounds and actors, and call durations. They record combat, weapons, hitboxes, enemy slot reuse, inherited movement, resistances, targeting and wandering. They also keep player names, the HUD, pause screens, scenery, moving parts, animations, orbs, projectiles, drops, sound cues and effects. Combo and magic unlock arrays are off by default in Demos. Critical hits remain visible, but probability checks and RNG coherence need RNG evidence.

### Customise a recording

- **Standard rules** lets you search settings by description or INI key. To disable logging, untick **Enable recording** and select **Save INI**. Existing logs remain available.
- **Custom rules** lets you choose fields and functions from the Vanilla reference or current recording, or type a mod-specific name. For example, add `wander_timer` to `properties` or `f_EnemyWalk` to `trace_functions`. You can select up to 24 properties and 16 functions.
- **INI preview** shows the proposed file. **Default INI** shows the commented example. Expand **Differences from defaults** to compare your changes. **Save as** writes a separate file.
- **Paranoid mode** collects more script detail and can increase file size and slow the game. Check names, private text and script data before sharing.

## Sharing and recovery

**If a recording was interrupted**, close the game and use **File → Recover log…** first. Studio saves a separate copy through the last recoverable tick. Open the recovered copy to export a selection.

**Export a clip without opening a tab.** Press **Ctrl+O**, select a finished Log, Demo or any part of a complete split set and choose **Export…**. Check the filename, then tick **Export selection**. Enter **Context**, **First tick** and **Last tick**. Both ticks must exist in that context. To save one tick, enter its number in both fields.

Choose **Save selection…** to keep the source format, or choose an available Demo or linked code option. Studio reads the selected recording to reconstruct the starting state. You can cancel while it works. Your original file, open tabs and playback positions stay unchanged.

| Goal | What to use |
| --- | --- |
| Send one fight | Press **Ctrl+E** for **Export selection**. Adjust the handles, enter tick numbers or use **Set here**. **Save selection…** includes both endpoints and keeps the original tick numbers and starting actor state. |
| Keep every recorded value | **Export → Save compressed copy…** preserves timings, RNG draws, scripts and embedded artwork. Studio checks the reconstructed data. |
| Try stronger lossless compression | **Export → Save with maximum compression…** works on a complete Log or a saved selection. Allow extra time and memory for large files. |
| Speed up repeated playback and seeking | **File → Extract for playback…** saves a local copy. If the recording is already open, use **Export → Extract for playback…**. |
| Shrink a playback copy | [Export a Demo or Reduced Demo](#make-a-demo-from-an-existing-run). Keep the Log for analysis. |
| Reduce the size of captured scripts | [Save with linked code…](#linked-code) if recipients have the matching playback packs. |
| Meet an attachment limit | [Split for sharing…](#split-files) creates parts that Studio reads together. |
| Inspect the raw data | **Export → Export original streams…** writes the streams to a new folder. |

For details on the extraction prompt and how to re-enable it, see [Speed up a compressed recording](START_HERE.md#speed-up-a-compressed-recording).

Before sending a file, check player names, private text and the mod author’s permissions. Compression and splitting preserve captured scripts. Even a short Log selection can include complete gameplay blocks for MAIN and the selected scenes, including multiple recorded versions. A Demo export omits the recorder’s script events, but embedded artwork can still include scripts. Check [Session → SWF code](#main-and-level-scripts) on the file you plan to send.

### Linked code

If a script matches a playback pack, Studio can store a reference to that script. If it has changed, Studio can store the differences. It keeps the full block unless it can verify that the link saves space and restores the original bytes exactly.

- For a clip, choose **Export selection → Save with linked code…**.
- For a complete Log with recorded scripts, choose **Export → Save with linked code…**. Studio uses maximum compression and keeps the linked copy only if it is smaller than the ordinary compressed copy.

In the [Mod menu](#choose-a-mod-for-analysis), select a pack or **Auto-detect mod**. **Embedded MAIN (from log)** and **Recorded only** disable new links.

Recipients without the matching playback packs can still play the Log but cannot read linked scripts. To avoid adding links, choose **Save with maximum compression…** or **Save selection…**.

### Split files

Choose **Export → Split for sharing…**. Enter a limit in MiB, such as `19.5`, and check the part count before saving. The default is **20 MiB** (20,971,520 bytes) per part, including its 128-byte header. Updates and repairs preserve custom limits. The command-line `split --limit` option uses bytes.

Keep all `.cctpart` files in one folder and open any one. Studio 0.9.7 and later accept identical duplicates. If copies conflict, put one complete set in a new folder and open a part there.

### Share artwork

- If the recipient has the same packs, send the original Log. The local cache stays on your PC. If Studio built a separate artwork copy from game files, send that copy with the list of required packs.
- **Resource packs → Save self-contained copy…** embeds artwork. Sounds still require regular packs.
- **Resource packs → Save smaller copy** replaces identical artwork with pack references. Recipients need the same packs.
- **Export → Compact copy…** can reduce redundant timing records in auxiliary contexts. For Demos with embedded artwork, it can replace matching resources with verified pack references. Keep the original file.

### Choose a compatible Studio version

| File or feature | Minimum Studio version |
| --- | --- |
| Standard compressed copies and Demos | 0.9.2 |
| Pack-linked copies with the Frost King teleport frames | 0.9.5 |
| Inspecting recorded scripts or opening newly linked artwork | 0.9.7 |
| Maximum-compression Logs and linked Vanilla scripts | 0.9.9 |
| Linked mod scripts | 1.0.0 |

A Log saved with maximum compression can still require Studio 0.9.9 after standard recompression. Keep the original if anyone uses an older version.

### Make a Demo from an existing run

Open a finished Log and choose **Export → Save as Demo…** or **Save as Reduced Demo…**. For one fight, use **Export selection** and choose either Demo option in the selection bar.

Studio saves a `.cctdemo` and leaves the original `.cctlog` open. The copy uses the Demo field list, drops RNG and intermediate property writes, and reuses matching resource packs.

From a terminal you can add up to seven extra fields. The optional range requires a context and both endpoints. Run these commands in the Studio installation folder. For the portable ZIP, use its versioned executable name.

```powershell
.\castle-telemetry-studio.exe save-demo run.cctlog -o run.cctdemo
.\castle-telemetry-studio.exe save-demo run.cctlog --compact-timing -o run-reduced.cctdemo
.\castle-telemetry-studio.exe save-demo run.cctlog --context 10 --first 6000 --last 6200 --fields agility,defense -o fight.cctdemo
```

### Command-line tools

To try maximum compression, choose a new filename and run this command in the Studio folder.

```powershell
.\castle-telemetry-studio.exe compress "run.cctlog" --max-compression --output "run-max.cctlog"
```

To inspect spawn order from a source checkout, install Python’s zstandard module with `python -m pip install zstandard`. Then run `python build-dependencies/enemy_spawns.py recording.cctlog s2_level9`. Add `--context 10 --visit 37` to focus on one visit. The report distinguishes a recorded spawn call from an enemy first seen in a snapshot.

## Settings and storage

Press **Ctrl+Comma** to open **Settings**. Drag an edge or corner to resize the window. In a dropdown, use **Up** and **Down** to browse, **Enter** to select or **Escape** to dismiss the list.

| Tab | What you can change |
| --- | --- |
| **Appearance** | Theme, individual colours, UI scale, compact spacing, panel visibility, Art library width and [where links open views](#side-by-side-views) |
| **Shortcuts** | Key bindings for controls and individual display options. **Show Studio in Windows Search** adds a Start menu shortcut for your Windows account. |
| **Sharing** | Import or export a JSON profile with pinned fields, filters, overlays, colours and shortcuts. Recordings, artwork and the recorder INI stay separate. |
| **Recordings** | Reopen the previous Log, cache artwork on game exit, reuse the cache or prompt for missing art |

Use **Default** beside a setting to restore just that value. **Undo** or **Ctrl+Z** reverses up to 48 recent Studio settings changes, including colour and shortcut edits. The history lasts until Studio closes. It cannot restore deleted files or change a saved recorder INI.

### Colours and presets

Open **Settings → Appearance → Presets** or **View → Presets** to browse 65 built-in palettes. **Dark** and **Light** come first, followed by the other palettes in alphabetical order.

In **Colours**, a rounded outline follows the pointer without changing the palette. Use **Up** and **Down** to preview colours throughout Studio. Press **Enter** or click a preset to apply it and close the list. **Escape** or a click outside the list restores the last confirmed choice.

- Changing a colour marks the preset **(modified)**. **Revert** beside a colour restores just that colour. **Revert** beside the preset and **Reset colours** restore all eight colours.
- **Intelligent randomise** generates light or dark palettes and checks text contrast against panels, windows, buttons and selected rows. Timeline labels adapt to each segment.
- Changing the accent or panel colour asks Windows to refresh the taskbar icon and the icons for registered `.cctlog`, `.cctdemo` and `.cctpart` files. Your default apps stay the same.

### Free space

The artwork cache holds up to **512 MiB** for up to **30 days**. Hold **Clear artwork cache** for two seconds to free space while preserving recordings, installed packs and open tabs.

**Clear telemetry logs… permanently deletes all files and subfolders in the selected `telemetry-logs` folder, including unrelated files.** Check the path, back up anything you need and close the game. Review the contents and confirm that Castle Crashers is closed before holding **Permanently clear telemetry logs** for two seconds.

## Updates

On Windows, open **Resource packs → Check for updates**. From Studio 0.9.4 onward, choose **Download and install** for [in-app updates](START_HERE.md#windows-updates). Close Castle Crashers before installing. Leave **Update game plugins** ticked for script capture and automatic helper shutdown. Untick it to update just Studio and the official packs.

Installed and portable copies verify changed files from the release ZIP. If partial downloads are unavailable, Studio checks the entire ZIP. You can keep backups for manual recovery or check again to restore missing official packs.

### Startup checks

The two optional startup checks are independent. Both start off by default.

- **Studio** shows progress under **Studio updates**. Hover for details. A tick means you are up to date. Select **!** to review a failed check and retry. Available updates open for review.
- **Castle Crashers** can check even if Studio is closed or recording is disabled. Open Studio once with **Check when Castle Crashers starts** ticked to register its location.

When the optional game startup check finds an update while Studio is open, **Studio updates ↑** appears in the toolbar. Select it when you are ready to review the update. The helper leaves the game in focus.

With Studio closed, the helper waits for the game window before offering to close Castle Crashers and open a verified copy of Studio. Choose **No** to keep playing. **Yes** asks the game to close normally. Unsaved progress may be lost. You still approve the download and installation separately.

To get this behaviour, keep **Update game plugins** ticked when updating to 1.0.1. If [the launch issue](https://github.com/JunkSphere/castle-telemetry/issues/2) persists, untick **Check when Castle Crashers starts** and check manually in Studio.

### Older versions and Studio-only installations

- **Studio 0.9.0–0.9.3** offers **Download and run Setup**. Studio verifies the installer before opening it. If you skip the game plugins during this upgrade, run Setup to migrate them before their first in-app update.
- **Upgrading from 0.9.4–0.9.6** may leave an older artwork helper running. Check for a **Castle Telemetry updates** window and let any artwork jobs finish. If Castle Crashers is closed and the helper is stuck, you may need to end it once in **Task Manager → Details** and retry.
- **Adding recording to a Studio-only installation** — Back up any customised recorder INI, then run Setup for your current version and choose **Add the recorder and helper (resets the recorder INI)**. Select the folder containing `castle.exe`. Setup creates `plugins` and offers to install the loader if `dinput8.dll` is missing.

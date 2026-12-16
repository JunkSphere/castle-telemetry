# Castle Telemetry 0.7.8 features

Castle Telemetry records what happened in a Castle Crashers session. Studio lets you replay it, inspect a single simulation tick or compare several runs. You can review an existing recording without installing the game.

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

## What changed in 0.7.8

- **Artwork on demand.** Open the original gameplay log. Studio can build artwork from matching playback packs and cache it locally. The recording stays the same size.
- **Independent tabs.** Switch to another recording while Studio indexes a log or prepares artwork. You can open the same run with and without art to compare the two views.
- **Level and HUD selection.** Pick scenery and sky separately from the game interface. Right-click one sprite or shape to hide every copy in the scene.
- **Refracted playback.** The renderer fixes a white rectangle and recognises the dinosaur mount’s own animation, including after the rider dismounts. Reopen the original gameplay log to get mount art missing from an older artwork copy.
- **Pause menu capture.** New recordings can include the in-game pause menu. Older recordings can still show the menu’s symbols in the Art library when matching artwork is available.
- **Music after seeking.** Starting playback partway through a looping track restarts the active loop. The Sounds panel stays selected across scene changes.
- **Ten more colour schemes.** Try Graphite, Moss, Copper, Horizon, Orchid or Cobalt for a dark theme. Linen, Sage, Lilac and Peach are lighter choices.

## Recordings and tabs

With the recorder installed through **cc-plugins**, play normally. Studio can stay closed. The recorder writes gameplay logs to `CastleCrashers\telemetry-logs`. The game uses 30 simulation ticks per second. Studio uses the recorded timestamps for playback.

- **Open recording** lists recent logs with a date, size, artwork status and estimated mod. Search by name or date, filter by file type, then use **Up**, **Down** and **Enter** to open a result.
- **Folder** changes the directory being searched. **File Explorer** lets you browse elsewhere. You can also drop a recording into Studio.
- **Open original** skips the artwork cache and the artwork prompt. Use it to inspect data immediately or compare with a related artwork copy.
- **+** opens another tab. Each tab remembers its position, zoom and selected actor. Changing tabs pauses playback. Close unused tabs to free memory.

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

1. Open the original `.cctlog`. Studio reuses valid cached art. Choose **Cache artwork now** when prompted to prepare missing art.
2. To start without art, choose **Continue without artwork**. Use **File → Auto artwork** later. **Open artwork copy** opens a matching older `-art.cctlog` when available.
3. If no installed set matches, choose the game’s `data` folder for that run and select **Check PAK hashes**. Review any files matched only by name, especially for older logs.
4. Choose **Use this folder and build copy** to save a separate file. Studio can link matching resources and include missing artwork. It blocks a copy when a recorded hash conflicts or a required file with a recorded hash is absent.

**Resource packs** lists installed packs and shows what the current recording uses. Modders can choose **Build resource pack from data folder** to make a local pack. **File → Embed artwork** accepts existing JSON artwork manifests.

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

## Display and hitboxes

Use the **Display** search field to find an option or attribute. New profiles start with camera bounds and health bars as the visible annotations.

- **Entity labels** has **Show all**, **Hide all** and separate categories. Click a label to change its whole category. You can hide animal orb labels while keeping the orbs, their shadows and health bars visible.
- **Actors and items** separates players, enemies, bosses, allies, animal orbs, drops and inactive objects. **Animation and height** controls sprites, poses, facing, frame counters, height numbers and guides from the ground to airborne characters.
- **Combat and effects** separates shots, impacts, explosions, splash magic, magic jumps, auras, trails, dust and damage numbers. Expand **Splash magic** to hide one recorded type. Switch the category off and back on to select all types.
- **Scenery and HUD** controls the background, foreground, sky, vignettes, game HUD and menus. **HP telemetry overlay** shows internal health separately from the game’s own display.
- **Camera and guides** includes the world grid, origin, BSP lines, waypoints and camera bounds. Untick **Position markers** to hide the white selection circle. Studio’s **Off-screen arrows** start off and are separate from the game’s hand.
- **Attack hitboxes** (**H**) shows recorded checks. **Hitbox targets** (**Ctrl+H**) jumps between checks. A check alone does not establish that damage occurred. For a Refracted geyser with an unknown target range, Studio draws only the known width.
- **Overlays** previews line patterns, colours and fills. Choose another style in the same menu to edit several guides in sequence.

## Actors and attributes

Click a marker, label or **Entities** row. **Inspect** shows the selected actor and, when recorded, the order of property changes within a tick.

- **Follow enemy** tracks an individual ID such as `#40`. **Follow slot** stays with a slot such as `E1` when another enemy takes it over.
- **Previous ID**, **Next ID** and **First tick** navigate between occupants. **Compare with** puts an earlier occupant’s last observed values beside the current ones. An equals sign marks equal readings. A dash means the value was unavailable.
- **Live values** keeps selected fields beside the action. Pin fields such as HP, `wander` or `magic_timer` to watch them change. **Graphs** shows trends over time.
- **Entities → Values** compares actors in a table. **Raw records** and the **Raw fields** checklist let you inspect the underlying readings.

## Analysis and diagnostics

| Tool | Question it helps answer |
| --- | --- |
| **Analysis** | How much damage, healing or DPS occurred in a scene or selected range? What happened at zero HP? |
| **Critical hits**, **Item drops** and **Weapon stats** | Which outcomes and equipment values were recorded? |
| **Priority number**, **AI role** and **Current prey** | Which actor was the enemy targeting? How did its priority change? |
| **Inputs** | Which buttons were held, and which ones did the game actually check? |
| **AS calls** | Which ActionScript functions ran on the selected tick? |
| **RNG** and **RNG coherence** | Which random-number records are available, and is the sequence consistent? |
| **Session** and **Unscoped / stats** | What did the recorder capture? Which diagnostics or events sit outside gameplay snapshots? |
| **Custom analysis** | How can I apply my own analysis script to a recording? |

Use **Inspect details** on the timeline to pause and read the capture flags. A missing gameplay world can be normal while loading or viewing a menu. **Dropped frames** counts playback performance separately.

## Music and sound effects

Turn on **Sound playback** in **Sounds**. The main view lists the current tick’s requests in order. **Art library → Sounds** lets you browse the scene, tick or whole context and filter music separately from effects.

- Select a sound and use **Up** or **Down** while paused to preview nearby sounds. **Preview once** works even when the sound is muted.
- Untick a sound to mute that exact asset across recordings. **All** applies to the filtered list. Clear the filters first to change the entire list.
- Enable **Match speed and pitch** to hear slower playback at a lower pitch and faster playback at a higher pitch. With it off, sound mutes above 1×. Previews stay at 1×.
- **Go to music start** jumps to the original cue. If you start halfway through a loop, Studio restarts the track from the beginning because the recording has no exact audio position.

## Recording rules

Open **File → Recording settings (INI)** with or without a log. Check the selected game folder. Changes take effect the next time the game starts.

- **Standard rules** lets you search 47 settings by description or INI key. To disable logging, untick **Enable recording** and select **Save INI**. Existing logs remain available.
- **Custom rules** lets you choose fields and functions from the Vanilla reference or current recording, or type a mod-specific name. For example, add `wander_timer` to `properties` or `f_EnemyWalk` to `trace_functions`. Each list accepts up to 16 names.
- **INI preview** shows the proposed file. **Default INI** shows the commented example. Expand **Differences from defaults** to compare your changes. **Save as** writes a separate file.
- **Paranoid mode** collects more script detail and can increase file size and slow the game. Check names, private text and script data before sharing.

## Sharing and recovery

| Goal | What to use |
| --- | --- |
| Share a run with people who have matching playback packs | Send the original `.cctlog`. The local cache stays on your PC. |
| Share with someone who lacks your art packs | **Resource packs → Save self-contained copy** embeds the art. Sounds still require regular packs. |
| Reduce an older art copy | **Resource packs → Save smaller copy** replaces identical resources with pack links. Share the list of required packs. |
| Save only a fight | **Export selection** (**Ctrl+E**) opens two timeline handles. Drag them, type ticks or use **Set here**. **Save selection** keeps both endpoints and the original tick numbers. |
| Meet a file size limit | **Export → Split for sharing** defaults to 19,000,000 bytes per part, including headers. Keep every part together and open any one. |
| Inspect the underlying data | **Export original streams** writes the recording streams to a new folder. **Compact copy** reduces redundant timing records in auxiliary contexts. |
| Recover an interrupted run | Close the game. Use **File → Recover log** to save a separate copy through the last recoverable tick. |

A recording can include player names, text and scripts. Review what you are sending before sharing it.

## Settings and storage

- **Appearance** offers themes such as Oak, Arcade and Venom, custom colours, UI scale, compact spacing and controls for swapping or hiding panels.
- **Shortcuts** lets you reassign controls and bind individual display options. **Defaults** shows current values beside defaults. Filter by **Changed only** to reset individual settings.
- **Sharing** exports and imports Studio settings as a JSON profile. Profiles can include pinned fields, filters, overlays, colours and shortcuts. Recordings, artwork and the recorder INI stay separate.
- **Recordings** controls reopening the previous log, using cached artwork and asking to cache missing artwork. The cache holds up to **512 MiB** for up to **30 days**.
- **Maximise window** gives long lists more space. **Restore window size** returns to the previous dimensions without resetting your choices.

**Clear artwork cache** frees space while preserving recordings, installed packs and open tabs. **Clear telemetry logs** permanently deletes every file and subfolder inside the selected `telemetry-logs` folder, including unrelated files. Check the path, back up what you need and close the game first. Both controls require a two-second hold.

## Updates

**Check for updates** checks GitHub releases. Optional checks when Studio starts and when Castle Crashers starts are independent and off by default. The game helper can notify you while Studio is closed, even with recording disabled.

Review the files and download size before choosing **Download and install**. Studio checks the files against SHA-256 hashes. **Keep backups after updating** retains copies of replaced files. **Restart Studio** reopens your current recording unless you untick **Reopen current recording**.

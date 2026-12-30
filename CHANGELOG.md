# Castle Telemetry changelog

[1.1.6](#116-unreleased) · [1.1.5](#115) · [1.1.4](#114) · [1.1.3](#113) · [1.1.2](#112) · [1.1.1](#111) · [1.1.0](#110) · [1.0.10](#1010) · [1.0.9](#109) · [1.0.8](#108) · [1.0.7](#107) · [1.0.6](#106) · [1.0.5](#105) · [1.0.4](#104) · [1.0.3](#103) · [1.0.2](#102) · [1.0.1](#101) · [1.0.0](#100) · [0.9.9](#099) · [0.9.8](#098) · [0.9.7](#097) · [0.9.6](#096) · [0.9.5](#095) · [0.9.4](#094) · [0.9.3](#093) · [0.9.2](#092) · [0.9.1](#091) · [0.9.0](#090) · [0.8.2](#082) · [0.8.1](#081) · [0.8.0](#080) · [0.7.9](#079) · [0.7.8](#078) · [0.7.7](#077) · [All downloads](https://github.com/JunkSphere/castle-telemetry/releases)

## 1.1.6 (unreleased)

- Studio can load Troll Mod recordings that include a separate `efish2.pak` alongside the supported auto-restock map. It verifies the exact numbered enemy file against installed packs and keeps the rest of the Troll artwork.
- **Follow camera** keeps the outgoing level in view while the next scene loads, including the explosion at the end of the level. This works when seeking directly to the transition.
- Studio can prepare the timeline while reader threads clear earlier records. It also reads repeated numeric attribute changes without building a separate tree of values for every change. The full details remain available when you select a tick.
- Standard compression uses a shorter search for matching gameplay data. Some copies may be slightly larger. **Maximum compression** keeps the full search and distributes work across available cores. Both modes remain lossless.
- **Manage recordings…** remembers completed session times for up to 1,024 unchanged recordings in the last folder. Studio still checks file compatibility, split sets and incomplete recordings on each visit.

## 1.1.5

[Released 30 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.1.5)

- After compression, open **Manage recordings…** (**Ctrl+O**) to see the saved copy selected in its folder. The list keeps the original session date. Choose **Compressed** to find copies ending in `-compressed`, `-max` or `-linked`, or search **All** by filename.
- **Reading session times…** appears while Studio checks the recording. Hover over a row to see what Studio is checking. **Unknown** means Studio could not determine that time.
- Opening a toolbar menu with the mouse no longer highlights the first available command. You can still use the arrow keys and **Enter**.
- New Logs and Demos use the UTC start time followed by the day, month and year, such as `14-05-09_30-12-2026.cctlog`. If that filename is taken, the recorder adds `-2`, `-3` and so on. The recording still contains the process ID and timing data.

For the shorter filenames, leave **Update game plugins** ticked when updating Studio, then restart the game. Existing recordings keep their names and data.

## 1.1.4

[Released 28 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.1.4) · [Experimental Linux viewer](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.1.4-desktop.1)

- Music registrations now stay within their game context. Registering, removing or clearing tracks in another context no longer changes which asset the recorder associates with a track.
- With sound capture enabled, Studio shows the [music fade request](https://github.com/JunkSphere/castle-telemetry/issues/23) and its parameter. Playback timing is unchanged while the duration and volume curve await live verification.
- Detailed Logs with RNG site tracing now report `snapshot_missing` when a call supplies arguments but none of the sampled slots can be read. This helps diagnose [missing actor arguments](https://github.com/JunkSphere/castle-telemetry/issues/18). Live attribution still needs verification.

Leave **Update game plugins** ticked, restart the game and record a new Log. Earlier recordings keep their original data.

## 1.1.3

[Released 27 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.1.3) · [Experimental Linux viewer](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.1.3-desktop.1)

The recorder now keeps [clip observations beyond 128 per tick](https://github.com/JunkSphere/castle-telemetry/issues/21) in detailed Logs. When a tick gets busy, the buffer grows to retain later calls, nested spans and linked writes to tracked actor properties. It reuses the allocated memory on later ticks.

Leave **Update game plugins** ticked when updating Studio, then restart the game and record a new Log. Clip tracing stays off by default. Existing recordings keep their original gaps. Demos omit the trace.

### Reading the trace

In **Raw records**, `clip_limit=0` in the session header indicates dynamic storage. Follow each tick’s `clip_trace` pages in `first` order through `total`. If memory runs out, the recorder keeps the entries it already has and reports `trace_omitted`. Check for missing pages and `dropped_records` separately. See the [Log format](https://github.com/JunkSphere/castle-telemetry/blob/v1.1.3/castle-telemetry/docs/LOG_FORMAT.md#clip-order-in-detailed-logs).

### Known limitations

A frame change alone cannot confirm that an anonymous timeline callback ran. The trace cannot identify which handler wrote a child clip’s own counter. [Issue #20](https://github.com/JunkSphere/castle-telemetry/issues/20) remains open for both gaps.

## 1.1.2

[Released 27 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.1.2) · [Experimental Linux viewer](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.1.2-desktop.1)

Detailed Logs can now trace animation clips for one actor. In **Raw records**, inspect `clip_trace` to see observed clip advances, named method calls, frame changes between samples and linked writes to tracked actor properties. Clip identities help distinguish replacements at the same depth.

Leave **Update game plugins** ticked when updating. Choose **Log** and open **File → Recording settings (INI)… → Standard rules → Gameplay**. Select one player or enemy slot starting at 1. Leave the other at 0. For write links, enable **Attributes → Changes within each tick**. Save the INI and restart the game. Both slots default to 0, which turns tracing off. Demos omit the trace.

The recorder now checks the selected actor’s own movie link. Earlier test builds could show an empty trace on every tick when the actor belonged to a loaded movie. To check a new Log, look for a nonzero player UID, clip observations and matching write orders under **Raw records**. Missing observations in earlier Logs cannot be recovered.

### Known limitations

- **Anonymous callbacks.** A named `onEnterFrame` call can appear when the recorder observes its dispatch. A frame change alone cannot confirm that an anonymous timeline callback ran, establish its order or show why it was skipped. Changes reversed between samples can go unseen.
- **Child clip counters.** Write links cover tracked actor properties. The trace cannot identify which handler wrote a child clip’s own counter.
- **Capture limits.** Use short recordings. The recorder keeps up to 128 observations per tick. Check `trace_omitted` and missing pages before interpreting a gap.

[Issue #20](https://github.com/JunkSphere/castle-telemetry/issues/20) remains open for anonymous callback detection and child-specific counter writes, both targeted for 1.1.3. See the [Log format](https://github.com/JunkSphere/castle-telemetry/blob/v1.1.2/castle-telemetry/docs/LOG_FORMAT.md#clip-order-in-detailed-logs) for field definitions.

## 1.1.1

[Released 27 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.1.1) · [Experimental Linux viewer](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.1.1-desktop.1)

- The **Troll Mod 5.1.2** playback pack now includes the correct `map.pak`. The previous copy always refilled items on the map. The correct copy checks the refill setting first. This difference changed the file fingerprint even though the artwork matched.
- Studio selects the map by its recorded fingerprint. Recordings made with the previous map still work. Studio continues to warn about unknown edits. The other 17 resource packs and `main.pak` are unchanged.
- Choose **Resource packs → Check for updates → Download and install** and reopen your recording. On Linux, rerun the [terminal installer](https://github.com/JunkSphere/castle-telemetry/blob/v1.1.1/docs/desktop-preview.md#linux-x86-64). You can keep your game files, settings and recordings.

## 1.1.0

[Released 27 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.1.0) · [Experimental Linux viewer](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.1.0-desktop.1)

- The recorder checks actor arguments independently of the receiver’s script context. This addresses a case where global `random(n)` calls could lose the actor passed to them. It can verify the current invocation from the interpreter frame even when the reported stack depth differs from the expected value.
- **RNG → Calls** shows why a check failed. Open **Raw records** to see which argument slots were captured and how the recorder verified the call. RNG results, draw counts and receiver labels keep their existing meaning.
- Leave **Update game plugins** ticked. Choose **Log**, enable **Random number generation (RNG)** and **Record random(n) call sites**, save the INI and restart the game. Older Logs cannot recover missing arguments. The recorder passed simulated multi-actor tests. A fresh gameplay capture is still needed to confirm [the reported case](https://github.com/JunkSphere/castle-telemetry/issues/18#issuecomment-8108837275).

## 1.0.10

[Released 27 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.0.10) · [Experimental Linux viewer](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.0.10-desktop.1)

- **RNG → Calls** can show verified actor arguments separately from the receiver. A [live test of 1.0.10](https://github.com/JunkSphere/castle-telemetry/issues/18#issuecomment-8108837275) found the arguments missing in the original Log.
- In **Hitbox targets** (**Ctrl+H**), follow directly observed projectile contacts in order. Check who blocked or was stunned, inspect positions and dimensions and see the check’s return value separately. When the game gives no direct evidence, the recipient stays unknown.
- Leave **Update game plugins** ticked when updating. Choose **Log** and open **File → Recording settings (INI)… → Standard rules → Gameplay**. Enable **Record random(n) call sites** with RNG, or **Record projectile contacts** with **Attack checks and hitboxes**. Save the INI and restart the game. Both features require a new Log.

## 1.0.9

[Released 26 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.0.9) · [Experimental Linux viewer](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.0.9-desktop.1)

- In **Entities**, expand `movement_trace` to compare each requested step with its start and end positions. Lane Y and body height stay separate. The recorder keeps up to 32 requests per gameplay tick and reports how many it omitted.
- In **RNG**, follow each `random(n)` call to its script location and actor UID when available. Calls with no native draw stay visible. The recorder distinguishes a global receiver from an unknown one and keeps the existing RNG stream format.
- Both options start off. Leave **Update game plugins** ticked when updating. Choose **Log**, open **File → Recording settings (INI)… → Standard rules → Gameplay** and enable **Record movement requests and results** or **Record random(n) call sites**. Keep RNG recording on for call sites. Select **Save INI** and restart the game. Both features need a new Log.

## 1.0.8

[Released 26 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.0.8) · [Experimental Linux viewer](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.0.8-desktop.1)

- In **File → Recording settings (INI)… → Standard rules → Gameplay**, turn on **Record input checks in order** for a detailed Log. It saves the first 128 checks per tick and reports how many were omitted. The usual summary covers the whole tick. This option is off by default.
- Detailed Logs can now show damage and healing separately even when both happen in one tick. Each observation includes health before and after, the potion count and the number of potions used when available. The cause stays unknown when the game provides too little evidence.
- Leave **Update game plugins** ticked when updating. Both changes require a new recording with the updated recorder.

## 1.0.7

[Released 26 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.0.7) · [Experimental Linux viewer](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.0.7-desktop.1)

- Choose **Views → RNG** in the left panel to follow random draws while **Positions** plays in the centre. Both **Views** menus list every view. Choose a view marked **⇄** to swap sides. Use **Close** to hide a side and **Left** or **Right** in the tab bar to open it again. Set where links open each view under **Settings → Appearance → Panels**.
- New online multiplayer recordings include the game’s ping for each player on each gameplay tick. Open **Inputs** to see milliseconds beside each slot. **Local** marks players on the recording computer. Update the game plugins in Setup or Studio to record ping. No additional ping plug-in is needed.
- In **Manage recordings…** (**Ctrl+O**), select a recording or any part of a complete split set. Choose **Export…**, tick **Export selection** and enter the context and both tick numbers. Studio includes both endpoints without opening a playback tab.
- Studio now draws each group of fills and outlines in the order recorded in the artwork. This fixes an earlier outline showing through a later fill, such as the green square over Medusa’s eye.

## 1.0.6

[Released 23 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.0.6)

- In **Manage recordings…** (**Ctrl+O**), choose **Export…** to compress a recording, save a linked or compact copy, convert to a Demo or export original streams. Select any part of a complete split set to export the whole recording. You can cancel an export without disturbing playback. For a shorter clip, open the recording and press **Ctrl+E** to select a range on the timeline.
- Each player’s inputs stay on a separate row during multiplayer playback. Hover over a row to read the full combination.
- In **Settings → Appearance → Colours**, a single rounded outline follows the pointer. The text and swatches stay in place. Arrow keys preview a preset, and **Enter** or a click applies it.
- The [Linux terminal installer](https://github.com/JunkSphere/castle-telemetry/blob/main/docs/desktop-preview.md#linux-x86-64) now finds the latest published x86-64 Studio build and the official packs from the latest stable release. Run the same command to update both.

## 1.0.5

[Released 22 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.0.5)

- **Open recording…** is now **Manage recordings…** (**Ctrl+O**). Select a Log or Demo and choose **Split for sharing…** or **Extract for playback…** without opening it. You can also extract from any part of a complete split set. Your current tab and playback position stay the same.
- The **Entity labels** checkbox shows or hides your chosen labels while the list is collapsed. **Enable all** and **Disable all** remain available inside. The redundant **Default** button has been removed from the group.
- In **Settings → Appearance → Colours**, press **Enter** or click a preset to apply it and close the list. Arrow keys still preview colours without saving them.
- **Steady labels** is on by default for new profiles and profiles without a saved preference. Studio keeps your existing choice. You can change it under **Display → Guides → Entity labels**.

## 1.0.4

[Released 22 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.0.4)

- Turn on **Display → Guides → Entity labels → Steady labels** to keep labels in place where possible during playback and single-tick steps. The values and connecting lines still follow each tick.
- Adjust **Label size** from 50% to 200% with the slider, the **−** and **+** buttons or **Alt + scroll** over the scene. You can assign keys in **Settings → Shortcuts → Camera**.
- Choose a Log in **Open recording…** and select **Rename…** to set, edit or clear its local display name. You can search by either name. The original filename stays visible and all parts of a split Log share one name. The first time you open a Log, enter a name or choose **Skip**. Studio remembers your choice. To turn off these prompts, go to **Settings → Recordings**.
- The Windows update prompt at game startup uses your saved Studio colours for its taskbar icon. Leave **Update game plugins** ticked to update the helper.
- Studio removes the temporary migration folder on the next normal exit from the default installation if the folder is empty.

## 1.0.3

[Released 22 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.0.3)

- Press **Shift + Left** or **Shift + Right** to jump five seconds. Add **Ctrl** to jump 5% of the current timeline instead. Change either distance or reassign the keys in **Settings → Shortcuts**. Playback continues if it was running and stays paused if you were inspecting a tick.
- The default Windows installation folder is now `Castle-Telemetry-Studio`. Setup moves existing installations from the old default automatically. Custom installation paths stay unchanged. If you update in Studio, the move takes place when you close the updated Studio with the game closed. If the destination is occupied, Studio keeps the original folder.

## 1.0.2

[Released 22 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.0.2)

- Uninstalling Castle Telemetry keeps `dinput8.dll` beside `castle.exe`, even if Setup installed it and the plugins folder is now empty. Other mods, including the ping plugin, can share this loader.

## 1.0.1

[Released 22 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.0.1)

- With Studio open, the game helper now shows an available update on the **Studio updates ↑** button and leaves Castle Crashers running. With Studio closed, the helper waits for the game window to settle before prompting. Keep **Update game plugins** ticked to install the new helper.
- Choose **File → Extract for playback…** to save a larger local copy that opens and seeks faster. You can also use **Export → Extract for playback…** on an open recording. The copy keeps every recorded stream and the original stays unchanged.
- Studio offers extraction before opening a heavily compressed recording. Choose **Open as is** to continue without extracting. Tick **Do not ask again** to skip future prompts. You can turn them back on in **Settings → Recordings**.
- Untick **Display → Guides → Hitbox labels** to hide attack names and ranges while keeping the boxes visible.
- In **Settings → Appearance**, use **Up** and **Down** to preview colour presets. Press **Enter** or click a preset to keep it. **Esc** restores the last confirmed colours. Scrolling now highlights only one row.

## 1.0.0

[Released 22 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.0.0)

- Hitboxes keep their attack names and verified ranges. Studio omits the “Depth unknown” label.
- **Analysis → Overjuggle** replaces **Damage at 0 HP** in the report list and custom analysis presets. The calculations are unchanged.
- **Export → Save with linked code…** can now shrink a complete Log. Studio uses maximum compression and keeps the linked copy only when it is smaller. You can also run `compress --link-code` with or without `--max-compression`.
- The **Mod** menu controls Analysis and optional linked exports. Studio remembers an installed mod locally for Logs with matching movie and PAK fingerprints. Choose **Auto-detect mod** to forget it.
- Complete Logs and selections can link recorded MAIN and level scripts to matching mod or Vanilla playback packs. Studio keeps a full block if it cannot verify a smaller reference or patch. Recipients need the matching packs to read linked scripts.

## 0.9.9

[Released 21 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v0.9.9)

- Choose **Export → Save with maximum compression…** for smaller Logs, including exported selections. Studio preserves gameplay, exact timestamps, RNG draws, recorded scripts and embedded artwork. Large files can take several minutes to compress and use more memory during playback. Use Studio 0.9.9 or newer to open these copies.
- Studio can open and recompress Logs from earlier compression previews. It checks that the original streams can be restored exactly.
- **Export selection → Save with linked code…** can store only the changes to a gameplay script when that saves space. Reading linked scripts requires the matching Vanilla playback pack. **Save selection** still includes captured scripts in full.
- **Split for sharing…** now uses MiB. The default is 20 MiB (20,971,520 bytes) per part, including its 128-byte header. Existing limits keep their exact byte count.

## 0.9.8

[Released 21 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v0.9.8)

- Studio exports Log selections faster by copying unchanged records and compressing large selections across multiple CPU cores.
- Demo selections without embedded artwork go straight to the Demo writer. Studio skips the temporary Log and keeps the final playback checks.
- Standard and maximum compression can compare encodings in parallel. Studio keeps the same compression settings and verifies the results. Compact copies also compress large Log streams in parallel.
- **Save compressed copy** can now shrink previously compressed Logs by aligning the RNG records before encoding them. Studio keeps the smaller result after checking every decoded byte. Maximum compression also tries a stronger RNG encoding.

## 0.9.7

[Released 21 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v0.9.7)

- Studio opens split Logs and Demos with identical copies of a part in the folder. It checks each copy and counts each part number once. Conflicting or damaged copies still trigger an error.
- When you approve an update, Studio asks the 0.9.7 helper to stop automatic artwork caching or dismiss an unused update prompt. Studio waits for the helper to exit. If a program still blocks the update, the warning names it and shows its process ID.
- Studio reports missing script revisions after an interrupted capture. Log selections retain capture warnings for MAIN and the included scenes.
- With the matching recorder and helper, a Log can save one complete gameplay block per version of MAIN and each loaded level, including modified PAKs. Check mod permissions before sharing.
- **Session → SWF code** shows the original frame for each recorded gameplay block. MAIN usually uses frame 2 and levels usually use frame 1. **Export SWF code…** saves the blocks, archives and index in a new folder.
- **Unscoped / stats** shows startup stages, session details and applicable IDs. Missing fields no longer appear as `null` in row titles.

## 0.9.6

[Released 21 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v0.9.6)

- **G** toggles full screen for Studio. **F** still toggles full screen for playback. Studio moves the previous **F11** default to **G** if that key is free. It keeps other assignments and leaves cleared shortcuts unassigned.
- **Studio updates** shows the progress and result of the optional startup check. Hover over it for details. Select **!** to read an error and retry. Available updates open for review.
- The Windows Search shortcut keeps your selected helmet colours after Studio closes. Studio saves the icon in seven sizes, verifies the shortcut and retries if Windows has it in use.

## 0.9.5

[Released 21 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v0.9.5)

- **F11** toggles full screen for Studio. **F** expands playback and hides the surrounding controls. Press it again to return to your previous view. Both shortcuts can be reassigned.
- **Display → Readouts → Player inputs** starts enabled on new profiles. Existing profiles keep their saved choice.
- Frost King teleport playback follows the recorded animation while his AI is inactive. When one position coordinate is missing, Studio checks the same tick’s display tree for a unique matching actor and preserves the recorded property in Inspect.
- King has crown-yellow panels, gold windows, purple text and his orange HUD colour on the timeline. Cultist has rose inactive segments. The Open Face Gray Knight preset has its corrected name. Edited presets retain their custom colours.
- Linux and macOS Studio previews are available separately from the Windows release. They open the same Logs, Demos and split files.

## 0.9.4

[Released 21 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v0.9.4)

- Studio updates installed and portable copies directly. Moving from 0.9.3 still runs Setup once. After that, **Check for updates** shows which files will change and how much to download. It can also restore missing official packs.
- Studio verifies changed files before replacing them. If the server ignores partial requests, Studio verifies the full ZIP instead. You can skip game plugins or keep backups for manual recovery.
- Setup gives Studio, the recorder and the artwork helper stable filenames so future updates keep shortcuts and file associations working.
- Twelve presets have revised colours and matching helmet icons. They are Blacksmith, Blue Knight, Green Knight, Orange Knight, Pink Knight, Red Knight, Cultist, Lethal, Necromancer, Saracen, Snakey and Thief. Studio preserves edited colours.

## 0.9.3

[Released 21 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v0.9.3)

- Setup and Studio explain all three recording presets. **Log** is the new installation default and keeps RNG draws and ordered changes within each tick. **Demo** retains timestamps for the events it records. **Reduced Demo** saves space by omitting selected event timestamps while keeping tick timing.
- **Save as Reduced Demo…** is available for a whole Log or a selected tick range. Both Demo exports leave the original intact.
- **Split for sharing** now defaults to 20 MB per part including its header. Updates and repairs keep the saved limit.
- The new shorter helmet has a tapered visor and a rounded jaw. Setup, Studio, the taskbar, managed shortcuts and recording icons in File Explorer share the new design.
- Added 33 colour presets, bringing the total to 65. **Dark** and **Light** come first, followed by the other choices in alphabetical order.
- The Knight palettes share white windows and black text. Their panels match the armour, with name-tag colours for gameplay and a secondary colour from the magic aura or open visor for pauses.
- **Lethal** pairs white text with burgundy panels and a red timeline. **Gold** uses the gold skull’s bright yellow, warm amber and ivory. **Beekeeper** adds honey-gold highlights to dark armour.
- The menu makes room for longer names alongside the colour samples.

## 0.9.2

[Released 21 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v0.9.2)

- Export selections from recovered recordings that still contain the original interruption report.

- Command line users can add `--max-compression` to `compress` and `save-demo`. For smaller playback exports, `save-demo --compact-timing` also omits selected event timestamps and records the omission in the Demo header.
- `--max-compression` now tries smaller encodings for precise timestamps, subtick writes and repeated drawing depths and colours. It also groups matching columns across text blocks. These options keep every byte selected for export.
- On multicore systems Studio can compress one block of a large Demo while reading the next. Studio also avoids extra copies of artwork strings during indexing and reuses decoded text when seeking within a block.
- The recorder compresses repeated drawing data, timing values and tick counters in Demos. **Save compressed copy…** now uses the same lossless techniques for Logs and Demos. Studio now stores changes in actor attributes, animation frames and positions, and groups drawing changes for the same symbol across nearby blocks. It checks that each group decodes exactly and keeps the smaller result.
- New compressed copies of Logs and Demos and all Demos recorded or exported with 0.9.2 require **Studio 0.9.2 or newer**. Logs written directly by the recorder keep their previous compatibility. Studio still reads older compressed copies.
- **Save compressed copy…** can now shrink Logs further by storing changes between subtick writes and predicting RNG values. It keeps every timestamp, raw value and correction needed to restore the original data.
- **Save compressed copy…** preserves every gameplay byte, recorded RNG draw and embedded artwork asset. The original stays in place. Older compressed recordings may shrink further.
- 005 — Open recording shows the file list before reading end times or checking split sets. Studio reads the last few blocks when possible and cancels pending checks when you close the list or change folders.
- Fixed clipped radio buttons on the Manage Studio page in Windows Setup.
- 001 — Setup now waits for removal to finish and cleans up the empty resource pack folder and settings left by 0.9.0. It also recognises the 0.9.1 test recorder and artwork helper.
- 001 — Uninstall keeps recordings by default. Opt in and hold the delete button for two seconds to remove recognised recordings and the empty `telemetry-logs` folder. Silent removal keeps recordings.
- 001 — Remove the cached installer and the unmodified loader supplied by Setup when no other plugins remain. Preserve existing loaders, other mods and custom files.
- BossR playback keeps the Corn Boss hidden while it is underground and restores the blue fill in two scissor animation poses.

## 0.9.1

[Released 20 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v0.9.1)

- 001 — Uninstall removes Studio preferences and managed caches. It keeps recordings by default and asks for separate confirmation before deleting them. An empty installation folder can remain.
- 003, 006, 012 — Appearance shows modified colours and offers Revert. Studio refreshes managed Windows icons after palette changes.
- 004, 005, 008 — File Explorer opens recordings in the running Studio window. The browser shows UTC start and end times. File dialogs remember successful folders independently.
- 007, 009 — BSP lines can be styled by type. World hazards includes fire, geysers and recorded hazard zones.
- 010, 023–025 — Preserve the recorded pause frame when resuming, compare source and playback timing at 1×, keep long translated labels inside the panels and update the HUD list during playback.
- 011, 013–022 — Resolve enemy animation dictionaries separately from shared thumbnails. Check the level and actor data when choosing BossR artwork and match nested animal orb pickups. Demos remain a work in progress.
- Keep the final scene visible while its recorded display tree is still present. Support older scenery shapes with an empty style reset at the end.

## 0.9.0

[Released 20 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v0.9.0)

- Windows Setup offers per-user installation, repair and uninstall. The first installation resets Studio and recorder preferences. Recordings and custom packs stay in place.
- A single installer supports a clean game folder containing `castle.exe`. It installs the recorder and artwork helper by default, creates `plugins`, adds the loader if missing and lets you add recording later without resetting Studio. The update screen explains which files Setup keeps temporarily.
- Setup registers Studio for logs, demos and split recordings. Double-click any part to open the set. Existing Windows defaults are respected.
- Choose from 14 languages and regional variants, including British and American English, Spanish (Spain and Latin America), Portuguese (Portugal and Brazil), French, German, Italian, Russian, Japanese, Korean and Chinese (Simplified and Traditional) in Setup or Studio.
- The recorder and optional shared loader stay with the game. Setup installs the artwork helper in the CastleTelemetry subfolder outside plugins.
- Studio flags unsupported recordings. On Windows, you can review a confirmed unsupported log before sending it to the Recycle Bin.
- **Demo** (`.cctdemo`) is selected by default for smaller recordings. **Demos are a work in progress in 0.9.0.** Characters, animations and effects may be missing or look wrong.
- Choose **Log** (`.cctlog`) for detailed analysis, including random number draws and the order of changes within a tick.
- New recorder configurations allow 4 ms for actor scans. **Session** identifies the first context and tick where an actor scan timed out.
- **Export → Save as Demo…** converts any supported log or a selected tick range. The original stays in place. A Demo cannot be converted back into a log.
- **Export → Save compressed copy…** keeps every recorded value in Logs and Demos. Demo exports use this compression automatically. These copies require Studio 0.9.0 or later.
- For Demos with embedded artwork, **Compact copy** can replace matching resources with verified pack references.
- Inspect enemy arrivals in a recording with the source tool `build-dependencies/enemy_spawns.py`. It reports first sightings separately when a spawn call is missing.

## 0.8.2

[Released 17 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v0.8.2)

- Updates within 0.8 continue to use the portable ZIP. When 0.9 is available, Studio will offer to download and verify Windows Setup. The first setup starts with fresh settings and keeps your recordings.
- After a successful plugin update, Studio can retire extra copies of older artwork helpers whose names and hashes match a published release.

- All Studio dropdowns support **Up** and **Down**. The highlight skips disabled choices and scrolls into view. **Enter** selects the highlighted choice. **Escape** closes the dropdown without applying a pending choice. The **Presets** list stays open after each selection so you can compare colours.
- Restored the Frost King in Crusades 2.1 recordings. Studio checks the level and boss artwork against their known file hashes and uses the recorded animation frame, including blank transitions.
- Kept **Inspect** steady as numbers change length during playback. Live values, entity labels, artwork, sound, the timeline and analysis views also make room for longer readings without rounding them to fit.

## 0.8.1

[Released 16 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v0.8.1)

### Windows

- If OpenGL fails before the Studio window opens, Studio retries once with Direct3D 12. It keeps the recording path and update options. Use `--direct3d` to start with Direct3D 12.
- The optional **cc-plugins** loader comes in its own folder for first-time installations. The updater leaves the game’s existing loader alone.
- After you agree to close the game for an update, the new helper asks Windows Explorer to open Studio. This keeps Studio separate from Steam’s game session. Install the matching recorder and helper to use the new behaviour.
- Studio applies the selected accent to the running window, taskbar group and Studio-managed Start menu shortcut. Windows can retain older pinned icons.

### Artwork and packs

- **Use pack artwork anyway** can preview a changed `map.pak`, `main.pak`, character or level PAK, including several changed files together. Studio lists the mismatches and requires a unique closest installed pack set with matching evidence and every required file.
- Preview artwork stays in the local cache. Studio omits substituted scripts and unverified level guides from the preview, and leaves preview artwork out of shared files. Automatic caching on game exit still requires a match.
- **Resource packs** shows each game or mod once with regular and playback availability side by side. Hover over a row to see its paths. Missing files, mismatched versions and custom packs stay visible.

### Studio controls

- **Overlays** opens on Camera bounds each time. Each style keeps its own settings. Removing the style selector’s Default button prevents it from unexpectedly selecting Melee.
- **Settings → Appearance → Presets** includes Dark, Light and the named palettes. Reset a single colour or restore the palette you started editing, even after randomising or restarting.
- Added two presets. **Afterglow** pairs coral with deep purple. **Hominid** uses neon green on violet.
- **Intelligent randomise** now generates both light and dark palettes from any preset. It checks text contrast on panels, windows, buttons and selected rows. Timeline labels adapt to each segment.
- Changed checklist options such as Screen shake use a readable **Default** button. Narrow Inspect controls use a drawn arrow with a tooltip.
- Use the X to close Settings and save changes. Removed the duplicate button at the bottom.
- Fixed shortcut capture while searching, pending confirmations after changing tabs, and imports clearing recording-specific visibility choices.
- Fixed repeated tab closes when holding Ctrl+W and tab shortcuts acting through open dialogs. Live values keeps the current actor when switching from slot tracking to ID tracking.
- Improved search for effects and paired artwork recordings. Fixed stale art shortcuts, keyboard preview looping, sound selections across contexts, and keyboard navigation after closing Updates.
- Empty reports and hidden graph series no longer overwrite the clipboard with an empty table. Slot inheritance clears stale row selections when filters change.

## 0.8.0

[Released 16 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v0.8.0)

### Sharing and artwork

- **Export → Split for sharing** accepts typed or pasted sizes in MB. It remembers the limit, defaults to 19 MB and shows the number of parts before saving.
- When only `main.pak` differs, **Use pack artwork anyway** loads an optional local preview. Studio remembers it for this recording, marks the tab **Art preview** and keeps the substitute scripts and preview artwork out of exports.

### Playback

- At normal speed or slower, Positions shows closely spaced ticks in order after a loading stall. It catches up to the recording clock if more than four ticks are due or the next frame is over 100 ms late.
- At normal speed or slower, Studio prepares up to four recorded frames ahead. Changing direction or jumping to another tick cancels obsolete work.
- Studio keeps recently drawn artwork in its bounded cache through loading screens. Separate level dictionaries prevent a symbol in one level from replacing another level’s artwork.
- Studio prepares nearby audio clips in the background. When a requested clip is still loading, the playback clock waits for it and the window remains interactive.
- Hover over **Dropped frames** to see the most recent skipped ticks, unusually short recorded intervals, fast playback and outstanding frame reads.

### Analysis

- All nine Analysis entries share **Entire recording**, **Tick range** and **Current scene**. Studio starts on the full recording and remembers the range within the recording tab. Reports show combined totals and separate gameplay sessions where applicable.
- **Graphs** and **Custom analysis** refresh after a range change. Code edits still need **Run**. **Restore draft** retrieves the custom script after opening a preset.
- **Critical hits** can copy its results to the clipboard. **Item drops** and **Weapon stats** show filtered totals and the number of matching rows out of the full selection.
- Only reports that consult the selected mod’s rules show the reference banner. Shortened the RNG coherence explanation without changing verification.

### Lists and visibility

- **Up** and **Down** follow the selected list, including after you untick a row.
- **Enabled only** and **Disabled only** remember which rows matched when you pressed the button. Press the same filter again to refresh, or choose **Show all**.
- In **Art → HUD → Screen**, hide the level-start name, shadow and arrow for one player or all players. Item wheels, player sprites and Studio labels remain independent.

## 0.7.9

[Released 16 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v0.7.9)

### Opening and inspecting recordings

- **Settings → Recordings → Cache artwork when the game closes** is off by default. Confirm the suggested cache folder or choose another. With both 0.7.9 game plugins installed, the helper can use Studio’s packs to cache artwork for completed logs after a normal exit, even with Studio closed. It leaves the original recording unchanged and creates no separate artwork copy.
- Each loading tab explains what Studio is doing. **Cancel** stops that load without interrupting other tabs. Cancelling artwork preparation keeps the original recording open.
- **Targeting** now collapses. **Current prey** identifies the targeted player by name and slot when available. Other actor references use the same matching rules. **Inspect** keeps the raw prey reference and now shows the recorded `body_y` separately from the displayed height.
- **Sounds → Restart music mid-level** is off by default. Starting or resuming playback waits for the next recorded music cue. Continuous playback still plays recorded cues when a visual frame is skipped.
- The guides explain where visual fallbacks and music timing can differ from the original session.

### Display and hitboxes

- **Display → Guides** brings together camera bounds, attack hitboxes, hurtbox targets, height, grid, markers and **Entity labels**. **Entity circles** controls the black dots independently of the white selection ring.
- In **Inspect**, hide a single placement or every instance of its type. Bringing the type back keeps individual exclusions. Changing the selected enemy leaves label positions in place.
- **Entity labels** expands by recorded type. You can hide labels for a single effect while keeping its artwork. Counts show how many distinct instances of each type appeared across the recording.
- **Attack hitboxes** shows depth when the recorded check or a verified script establishes the range. Studio recognises Chaos Unleashed magic jump checks and labels splash checks that use the melee routine. Empty melee checks have their own count.
- **Hurtbox targets** marks the recorded ground position of each checked defender. With the new recorder, Studio can mark the position at the check. Older logs may show a labelled tick sample. The cross does not imply a collision radius.
- Select an item wheel in **Art → HUD → Screen** to hide one wheel or every wheel while leaving the player visible.
- The recorder recognises pause menus by their recorded stage layout even when the sound properties are unavailable. Update the recorder and make a new recording for pauses that earlier versions missed.
- Studio draws detached character effects that still have a matching recorded animation after they leave the entity list.
- Fixed duplicated map captions when the same text field was captured in the level and HUD. Artwork caching now finds skies behind placeholder clips, including the sky in `s_level4`.

### Settings and updates

- **Undo** in Settings and **Ctrl+Z** reverse up to 48 recent Studio settings changes, including colours, key bindings, update and cache preferences.
- **Randomise colours** creates a new palette. **Intelligent randomise** checks text contrast by default. The running taskbar icon follows the Studio theme.

- Toolbar menus close when you move the pointer away. A short delay lets you reach submenus. Drag a window edge or corner to resize it. The separate maximise and restore buttons have been removed.
- Studio offers to create a Start menu shortcut for Windows Search at startup. Tick **Don’t ask again** to skip future prompts. **Settings → Shortcuts → Show Studio in Windows Search** lets you add or remove the shortcut. It follows in-app updates.
- **Default** buttons beside individual settings replace the Defaults tab. Compact lists show **↺** beside changed items.
- **Colour scheme** stays open while you try different palettes. Click outside or press **Escape** to keep your choice.
- **Update game plugins** is ticked by default. Studio looks for the installed recorder and helper. Use **Choose folder…** to set the game or plugins folder, or untick the option to update only Studio and remember the folder.
- Both startup checks remain optional and off by default. Open Studio 0.7.9 once with **Check when Castle Crashers starts** enabled to register it. The 0.7.9 helper can offer to close the game normally and open a verified copy of Studio to review an update. Older helpers show a notice only. You still choose **Download and install** before anything is installed.

## 0.7.8

[Released 16 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v0.7.8)

### Artwork and sharing

- The Windows ZIP includes nine playback packs alongside the nine regular packs, covering Vanilla and all eight supported mods including Chaos Unleashed.

- Opening a recording reuses valid cached artwork. If there is no cache, choose **Cache artwork now** or **Continue without artwork**. **Open original** skips both the cache and the prompt.
- With matching playback packs, share the original `.cctlog`. The local cache adds no bytes to it. Studio no longer generates artwork when the game closes.
- If the packs are missing artwork, Studio compares the recording’s PAK hashes with the selected game files. Review the results before creating a separate shareable copy. Studio links matching resources and includes missing artwork where possible.
- **Settings → Recordings** controls reopening, artwork prompts and storage. Clear the artwork cache separately from the telemetry logs. Clearing the logs removes all files and subfolders inside the selected folder. Both actions require a two-second hold.

### Playback and inspection

- Switch tabs while another recording is indexing or preparing artwork. You can open the same recording with and without artwork in separate tabs.
- **Art** separates **Level** and **HUD**. The sky belongs to Level. HUD includes the screen filters, direction prompt and pause menu. Click within the current tab or double-click to select the topmost artwork across tabs.
- Right-click a shape or sprite and tick **Disable all of this type**. Untick it to restore the group while preserving individually hidden placements.
- Fixed a white rectangle in Refracted and added the missing dinosaur mount. Rebuild from the original gameplay log to see mounts absent from older artwork copies.
- The recorder captures pause-menu frames when **Menus and HUD** is enabled. Replaying the menu selection requires a new recording.
- Music can resume from the start of the active loop when playback starts in the middle of a scene. The Sounds panel stays selected across scene changes.

### Display and settings

- Fixed stale swatches when switching from a preset such as Plum to Dark or Light. Studio updates all eight colours and remembers hand-edited colours for **Custom**.
- Added Graphite, Moss, Copper, Horizon, Orchid, Cobalt, Linen, Sage, Lilac and Peach.
- The new [feature guide](https://github.com/JunkSphere/castle-telemetry/blob/v0.7.8/FEATURES.md) lists controls, recording options and analysis tools.
- **Gameplay only** keeps the viewport in place. Label visibility stays in **Display**. Height guides draw over the artwork and off-screen arrows start disabled.
- Choose styles directly in **Overlays** without closing the menu. Show or hide camera bounds and hitboxes in **Display → Camera and guides**.
- **Restore window size** makes the window control distinct from resetting settings. The update window keeps its action buttons visible while you scroll.

## 0.7.7

[Released 16 December 2026](https://github.com/JunkSphere/castle-telemetry/releases/tag/v0.7.7)

- **Playback** skips off-screen work, keeps frequently used shapes in memory and draws smaller masked areas. These changes also help when viewing the whole level.
- **Sounds** has a checkbox for each sound and an **All** checkbox for the filtered list. Select a sound and use the arrow keys to preview others while paused. **Match speed and pitch** lets music and effects follow playback speed from 0.25× to 8×. It is off by default.
- **Fit camera** follows the recorded camera, with the original aspect ratio. Drag or zoom to leave this view.
- **Open recording** lists local recordings by date, artwork status, size and estimated mod. Use **File Explorer** to browse directly. Open another tab with **+** or Ctrl+O. Each tab keeps its own position, zoom and selected actor.
- **Settings → Appearance** can reopen the previous recording on startup. This is on by default. Generating missing artwork on first open is optional and off by default.
- **Display** has expandable lists of the types recorded in the session, including splash magic. Switch a category off and on to show all its types. Select a label to hide all labels of that type.
- **Hitbox targets** can jump to the previous or next recorded attack check. Refracted support includes projectile bounds and lava geyser checks. Install the updated plugins to record the target’s geyser range and immunity. Studio marks width-only checks when the range is unknown.
- **Rendering** corrects shop prices, overlapping text and scenery, clipped text and animal orb shadows. The art panel can be made narrower.
- **Settings → Defaults** lists current and default values. Reset individual settings, filter shortcuts by assignment, maximise windows and choose from new colour schemes including Oak, Arcade and Venom. Changes to UI scale apply when you release the slider.
- **Studio updates** keeps the response buttons visible while the file list scrolls. The restart option reopens the current recording unless you untick it. Update both game plugins to use **Check when Castle Crashers starts** even when Studio is closed.
- **Recorder** captures nested clips in active effects, including the fill and position of Refracted enemy health bars. Older recordings without those clips omit the mod’s bar. Studio’s separate health bar overlay remains available.

All nine resource packs are unchanged.

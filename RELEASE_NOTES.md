# Castle Telemetry for Windows

[Full feature list](FEATURES.md) · [Changelog](CHANGELOG.md) · [Installation and controls](START_HERE.md) · [Published releases](https://github.com/JunkSphere/castle-telemetry/releases)

Castle Telemetry aims to record each Castle Crashers play session exactly as it happened. Studio reconstructs gameplay tick by tick from recorded states and events. It doesn’t simulate missing player actions. If visual details are missing, Studio may use fallback artwork or draw objects in a different order. When you start playback partway through a song, Studio waits for the next recorded music cue by default.

**Updating from 0.9.4–0.9.9** — Close Castle Crashers and choose **Check for updates** in Studio. Leave **Update game plugins** ticked for script capture and automatic helper shutdown, then choose **Download and install**. Studio verifies the files and keeps your settings and recordings.

When upgrading from 0.9.4–0.9.6, check for a **Castle Telemetry updates** window and let any artwork jobs finish. If Castle Crashers is closed and an older artwork helper is stuck, you may need to end that helper once in **Task Manager → Details** and retry.

**Windows launch issue** — [An unconfirmed report](https://github.com/JunkSphere/castle-telemetry/issues/2) describes Castle Crashers exiting before any prompt when Studio is open and an update is available. If this happens, try opening **Resource packs → Check for updates** in Studio and unticking **Check when Castle Crashers starts** before launching the game again.

**New installations** — You only need **castle-telemetry-setup.exe**. This single installer includes Studio, the official resource packs and the optional recording tools. A fresh installation resets Studio preferences and keeps existing recordings. You can install Studio alone and run the same installer later to add recording, repair or uninstall.

To record, select the folder containing `castle.exe`. Setup creates `plugins` for the recorder and `CastleTelemetry` for its helper. Leave the loader selected to install `dinput8.dll` if missing. Setup keeps any existing loader. Installing the recorder resets its INI, so save a copy of any custom settings first.

Setup selects **Log** (`.cctlog`) by default. Logs keep random number draws, detailed actor data and the order of changes within each tick.

**Demo** (`.cctdemo`) keeps individual event timestamps but skips RNG draws and ordered property changes. **Reduced Demo** uses the same file type and omits some timestamps for drawing updates, function calls, camera samples and player names. It retains tick timing. Both Demo modes are a work in progress. Some characters, effects or animations may be missing or look wrong.

You can export either Demo from a Log. Keep the Log for analysis because omitted data cannot be restored. **Split for sharing** starts at 20 MiB per part (20,971,520 bytes including the header). Updates and repairs keep your saved limit.

**Sharing recordings** — If you choose **Save with linked code…**, recipients need the matching playback packs to read linked scripts. Use Studio 1.0.0 or newer for mod links and 0.9.9 or newer for Vanilla links. Without the packs, recipients can still play the recording.

Use **Studio 0.9.7 or newer** to inspect recorded scripts or open copies with newly linked artwork. Standard compression and Demos require at least Studio 0.9.2. Logs saved with maximum compression can require Studio 0.9.9 even if you later save a standard compressed copy. Pack-linked copies with the new Frost King teleport frames require at least Studio 0.9.5. Even a short Log selection can include complete mod scripts. Check names, private text and the mod author’s permissions before sharing. Embedded artwork can also contain scripts.

Share the original log with people who have the matching packs. Enable **Cache artwork when the game closes** if you want the helper to prepare artwork in the cache folder. This starts off.

**Upgrading from 0.9.0–0.9.3** — Close Studio, Castle Crashers and the artwork helper. Run Setup and select **Update this installation** to keep your existing settings and recordings. If you use the recorder, leave **Update game plugins** ticked so Setup can move the recorder and artwork helper to their new filenames.

Uninstall keeps your recordings by default. Check the displayed folder and hold the delete button for two seconds to remove recognised recordings and the empty `telemetry-logs` folder.

<!-- version-history -->

## Features

- **Recording** — Record gameplay at 30 simulation ticks per second. Choose Log for detailed analysis, Demo for playback with event timestamps or Reduced Demo for smaller files.
- **Playback** — Timeline, scene selection, single-tick stepping, reverse playback and adjustable speed. Press **G** to toggle full screen for Studio or **F** to expand playback.
- **Display** — Level artwork, character animations, projectiles, effects, camera bounds, BSP lines, waypoints and hitboxes.
- **Inspection** — Tracking by entity ID or slot, changes within a tick, live values and graphs.
- **Analysis** — Damage, DPS, healing, Overjuggle, critical hits, item drops, weapon stats, AI roles, slot inheritance and RNG coherence. Custom analysis scripts.
- **Resource packs** — Mod detection, sprite previews and optional sound playback.
- **File tools** — Artwork caching, interrupted log recovery, selection export, compact copies and file splitting.
- **Settings** — Keyboard shortcuts, colours, overlay styles, layout and shareable profiles.
- **Updates** — Manual checks and optional startup checks. Downloads require approval.

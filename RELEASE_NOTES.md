# Castle Telemetry for Windows

[Full feature list](FEATURES.md) · [Changelog](CHANGELOG.md) · [Installation and controls](START_HERE.md) · [Published releases](https://github.com/JunkSphere/castle-telemetry/releases)

Castle Telemetry aims to record each Castle Crashers play session exactly as it happened. Studio reconstructs gameplay tick by tick from recorded states and events. It doesn’t simulate missing player actions. If visual details are missing, Studio may use fallback artwork or draw objects in a different order. When you start playback partway through a song, Studio waits for the next recorded music cue by default.

**Updating from 0.9.4 or 0.9.5** — Choose **Check for updates → Download and install** in Studio. Close Castle Crashers first if updating game plugins. Studio verifies the files, skips unchanged packs when possible and keeps your settings and recordings.

**New installations** — You only need **castle-telemetry-setup.exe**. This single installer includes Studio, the official resource packs and the optional recording tools. The first 0.9 installation resets Studio preferences and keeps existing recordings. You can install Studio alone and run the same installer later to add recording, repair or uninstall.

To record, select the folder containing `castle.exe`. Setup creates `plugins` for the recorder and `CastleTelemetry` for its helper. Leave the loader selected to install `dinput8.dll` if missing. Setup keeps any existing loader. Installing the recorder resets its INI, so save a copy of any custom settings first.

Setup selects **Log** (`.cctlog`) by default. Logs keep random number draws, detailed actor data and the order of changes within each tick.

**Demo** (`.cctdemo`) keeps individual event timestamps but skips RNG draws and ordered property changes. **Reduced Demo** uses the same file type and omits some timestamps for drawing updates, function calls, camera samples and player names. It retains tick timing. Both Demo modes are a work in progress. Some characters, effects or animations may be missing or look wrong.

You can export either Demo from a Log. Keep the Log for analysis because omitted data cannot be restored. **Split for sharing** starts at 20 MB per part including the header. Updates and repairs keep your saved limit.

**Sharing recordings** — Use **Studio 0.9.2 or newer** to open a Log or Demo compressed with 0.9.2 through 0.9.6. The same requirement applies to Demos recorded or exported by those versions. Pack-linked copies that use the new Frost King teleport frames require Studio 0.9.5 or newer. **Export → Save compressed copy…** keeps the original and preserves every gameplay record, timestamp, RNG draw and embedded artwork asset. Logs written directly by the recorder keep their previous compatibility. Studio still opens older compressed copies.

Share the original log with people who have the matching packs. Enable **Cache artwork when the game closes** if you want the helper to prepare artwork in the cache folder. This starts off.

**Upgrading from 0.9.0–0.9.3** — Close Studio, Castle Crashers and the artwork helper. Run Setup and select **Update this installation** to keep your existing settings and recordings. If you use the recorder, leave **Update game plugins** ticked so Setup can move the recorder and artwork helper to their new filenames.

Uninstall keeps your recordings by default. Check the displayed folder and hold the delete button for two seconds to remove recognised recordings and the empty `telemetry-logs` folder.

<!-- version-history -->

## Features

- **Recording** — Record gameplay at 30 simulation ticks per second. Choose Log for detailed analysis, Demo for playback with event timestamps or Reduced Demo for smaller files.
- **Playback** — Timeline, scene selection, single-tick stepping, reverse playback and adjustable speed. Press **G** to toggle full screen for Studio or **F** to expand playback.
- **Display** — Level artwork, character animations, projectiles, effects, camera bounds, BSP lines, waypoints and hitboxes.
- **Inspection** — Tracking by entity ID or slot, changes within a tick, live values and graphs.
- **Analysis** — Damage, DPS, healing, critical hits, item drops, weapon stats, AI roles, slot inheritance and RNG coherence. Custom analysis scripts.
- **Resource packs** — Mod detection, sprite previews and optional sound playback.
- **File tools** — Artwork caching, interrupted log recovery, selection export, compact copies and file splitting.
- **Settings** — Keyboard shortcuts, colours, overlay styles, layout and shareable profiles.
- **Updates** — Manual checks and optional startup checks. Downloads require approval.

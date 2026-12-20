# Castle Telemetry for Windows

[Full feature list](FEATURES.md) · [Changelog](CHANGELOG.md) · [Installation and controls](START_HERE.md) · [Published releases](https://github.com/JunkSphere/castle-telemetry/releases)

Castle Telemetry aims to record each Castle Crashers play session exactly as it happened. Studio reconstructs gameplay tick by tick from recorded states and events. It doesn’t simulate missing player actions. If visual details are missing, Studio may use fallback artwork or draw objects in a different order. When you start playback partway through a song, Studio waits for the next recorded music cue by default.

You only need **castle-telemetry-setup.exe**. This single installer includes Studio, the official resource packs and the optional recording tools. The first 0.9 installation resets Studio preferences and keeps existing recordings. You can install Studio alone and run the same installer later to add recording, repair or uninstall.

To record, select the folder containing `castle.exe`. Setup creates `plugins` for the recorder and `CastleTelemetry` for its helper. Leave the loader selected to install `dinput8.dll` if missing. Setup keeps any existing loader. Installing the recorder resets its INI, so save a copy of any custom settings first.

**Demo is selected by default and is a work in progress in 0.9.2.** Demos (`.cctdemo`) are smaller and easier to share. Some characters, effects and animations may be missing or look wrong during playback.

Choose **Log** (`.cctlog`) for deeper analysis. Logs take more space and keep random number draws and changes within each tick. You can export a smaller Demo from a Log, but you cannot convert a Demo back into a Log.

**Sharing recordings** — Use **Studio 0.9.2 or newer** to open a Log or Demo compressed with 0.9.2. The same requirement applies to Demos recorded or exported with 0.9.2. **Export → Save compressed copy…** keeps the original and preserves every gameplay record, timestamp, RNG draw and embedded artwork asset. Logs written directly by the recorder keep their previous compatibility. Studio still opens older compressed copies.

Share the original log with people who have the matching packs. Enable **Cache artwork when the game closes** if you want the helper to prepare artwork in the cache folder. This starts off.

**Upgrading from 0.9.0 or 0.9.1** — Close Studio, Castle Crashers and the artwork helper. Run Setup and select **Update this installation** to keep your settings and recordings.

Uninstall keeps your recordings by default. Check the displayed folder and hold the delete button for two seconds to remove recognised recordings and the empty `telemetry-logs` folder.

<!-- version-history -->

## Features

- **Recording** — Record gameplay at 30 simulation ticks per second. Choose Demo for smaller files or Log for extra detail, including RNG state.
- **Playback** — Timeline, scene selection, single-tick stepping, reverse playback and adjustable speed.
- **Display** — Level artwork, character animations, projectiles, effects, camera bounds, BSP lines, waypoints and hitboxes.
- **Inspection** — Tracking by entity ID or slot, changes within a tick, live values and graphs.
- **Analysis** — Damage, DPS, healing, critical hits, item drops, weapon stats, AI roles, slot inheritance and RNG coherence. Custom analysis scripts.
- **Resource packs** — Mod detection, sprite previews and optional sound playback.
- **File tools** — Artwork caching, interrupted log recovery, selection export, compact copies and file splitting.
- **Settings** — Keyboard shortcuts, colours, overlay styles, layout and shareable profiles.
- **Updates** — Manual checks and optional startup checks. Downloads require approval.

# Castle Telemetry for Windows

[Full feature list](FEATURES.md) · [Changelog](CHANGELOG.md) · [Installation and controls](START_HERE.md) · [Published releases](https://github.com/JunkSphere/castle-telemetry/releases)

Castle Telemetry aims to record each Castle Crashers play session exactly as it happened. Studio reconstructs gameplay tick by tick from recorded states and events. It doesn’t simulate missing player actions. If visual details are missing, Studio may use fallback artwork or draw objects in a different order. When you start playback partway through a song, Studio waits for the next recorded music cue by default.

Run **castle-telemetry-setup.exe** to install Studio and its resource packs, choose your language and set the locations for recordings and cache files. The first 0.9 installation resets preferences. It leaves existing recordings in place. Run Setup again to repair or uninstall.

For recording, select your Castle Crashers folder. The recorder goes in `plugins`. Setup puts the matching artwork and update helper in the game's `CastleTelemetry` subfolder. The bundled cc-plugins loader is optional. Setup leaves an existing `dinput8.dll` in place.

Choose **Verification** for a full record or **Demo** for smaller playback recordings. Share the original log with people who have the matching packs. Enable **Cache artwork when the game closes** if you want the helper to prepare artwork in the cache folder. This starts off.

<!-- version-history -->

## Features

- **Recording** — Local gameplay logs at 30 simulation ticks per second. Player names, inputs, entity attributes, ActionScript calls and RNG state.
- **Playback** — Timeline, scene selection, single-tick stepping, reverse playback and adjustable speed.
- **Display** — Level artwork, character animations, projectiles, effects, camera bounds, BSP lines, waypoints and hitboxes.
- **Inspection** — Tracking by entity ID or slot, changes within a tick, live values and graphs.
- **Analysis** — Damage, DPS, healing, critical hits, item drops, weapon stats, AI roles, slot inheritance and RNG coherence. Custom analysis scripts.
- **Resource packs** — Mod detection, sprite previews and optional sound playback.
- **File tools** — Artwork caching, interrupted log recovery, selection export, compact copies and file splitting.
- **Settings** — Keyboard shortcuts, colours, overlay styles, layout and shareable profiles.
- **Updates** — Manual checks and optional startup checks. Downloads require approval.

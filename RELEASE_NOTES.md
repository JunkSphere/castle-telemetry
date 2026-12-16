# Castle Telemetry for Windows

[Full feature list](FEATURES.md) · [Changelog](CHANGELOG.md) · [Installation and controls](START_HERE.md) · [Published releases](https://github.com/JunkSphere/castle-telemetry/releases)

Castle Telemetry aims to record each Castle Crashers play session exactly as it happened. Studio reconstructs gameplay tick by tick from recorded states and events. It doesn’t simulate missing player actions. If visual details are missing, Studio may use fallback artwork or draw objects in a different order. When you start playback partway through a song, Studio waits for the next recorded music cue by default.

The Windows ZIP includes Studio, the recorder and its matching helper. Close Castle Crashers before updating both game plugins. Keep your INI, loader and other plugins. If your game has no loader, follow the first-install instructions in `cc-plugins/README.txt`.

Keep the included `resource_packs` folder beside Studio. Open your original gameplay log and select **Cache artwork now** if prompted. You can share the original recording with anyone who has matching packs.

To prepare artwork with Studio closed, update both game plugins to 0.7.9 or later and tick **Settings → Recordings → Cache artwork when the game closes**. Confirm the suggested cache folder or choose another. This is off by default. After a normal exit the helper caches artwork for successfully completed logs without creating separate copies.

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

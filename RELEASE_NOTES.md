## Castle Telemetry 0.7.6 for Windows

[Download the Windows essentials](https://github.com/JunkSphere/castle-telemetry/releases/download/v0.7.6/castle-telemetry-windows.zip)

Studio, recorder, artwork helper and nine resource packs for Windows.

## Changes since 0.7.5

- **File → Recording settings (INI)** lets you turn logging on or off, search all 48 rules, add custom fields and functions, preview your changes and copy the default INI.
- New profiles show camera bounds and health bars. Entity labels, the grid and other guides start hidden. Saved profiles keep their display settings.
- **Open recording** looks for the artwork folder. **Recover log** opens the folder for original recordings.
- **Inspect details** pauses playback and explains the capture flags on the selected tick.
- Text in the lobby uses the original text field alignment. The player name above the arrow and its shadow follow the text recorded by the game, even when Studio labels are hidden.
- Loading fades cover the HUD in the recorded order. The camera uses the recorded screen size when world bounds are unavailable during loading.
- The level11 sky stays visible across the animation loop when recorded placements match the artwork.
- Loading a frame during playback no longer interrupts music. **Sounds > Go to music start** jumps to the recorded loop request.
- Artwork reports distinguish missing pre-rendered images from the recorded placements Studio can still draw.
- **Check for updates** includes a Steam launch option you can copy. It enables a background check when Castle Crashers starts. The helper only shows a notice for a newer release. To install it, close the game and approve the update in Studio.
- **Keep backups after updating** is off by default. Studio keeps temporary copies during installation for automatic rollback. Existing backups stay in place.

Install both updated files in the game’s `plugins` folder to use the optional startup check. All nine resource packs are unchanged.

## Features

- **Recording** — Local gameplay logs at 30 simulation ticks per second. Player names, inputs, entity attributes, ActionScript calls and RNG state.
- **Playback** — Timeline, scene selection, single-tick stepping, reverse playback and adjustable speed.
- **Display** — Level artwork, character animations, projectiles, effects, camera bounds, BSP lines, waypoints and hitboxes.
- **Inspection** — Tracking by entity ID or slot, changes within a tick, live values and graphs.
- **Analysis** — Damage, DPS, healing, critical hits, item drops, weapon stats, AI roles, slot inheritance and RNG coherence. Custom analysis scripts.
- **Resource packs** — Mod detection, sprite previews and optional sound playback.
- **File tools** — Artwork generation, interrupted log recovery, selection export, compact copies and file splitting.
- **Settings** — Keyboard shortcuts, colours, overlay styles, layout and shareable profiles.
- **Updates** — Manual checks and optional startup checks. Downloads require approval.

## Resource packs

- Vanilla 3.3
- BossR 2.0
- Chaos Unleashed 4.0.7.4
- Crusades 2.1
- Industrial Prince Mod v5.1.5
- Locked Level 1 1.1
- Refracted 1.2.4
- Troll Mod 5.1.2
- Vanilla+ 2.6.6.2

[Installation and controls](https://github.com/JunkSphere/castle-telemetry/blob/v0.7.6/START_HERE.md)

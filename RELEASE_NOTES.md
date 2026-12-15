## Castle Telemetry 0.7.4 for Windows

[Download the Windows essentials](https://github.com/JunkSphere/castle-telemetry/releases/download/v0.7.4/castle-telemetry-windows.zip)

Studio, recorder, artwork helper and nine resource packs for Windows.

## Changes since 0.7.3

- The recorder reads text from the game’s display fields. Studio uses those readings for HUD names, character levels, gold and item counts. A recorded zero appears as zero. If a reading is missing, the field stays blank.
- The artwork helper includes the game’s bitmap font for text such as the door message in level6.
- Smoke effects use recorded child frames. Studio hides effects with missing animation data instead of leaving the first frame on screen.
- Labels can use space above a fight and over background scenery. Bosses and paintings still take priority.
- The Overlays menu stays open while you tick options. Playback above 1× mutes sound automatically.
- **Settings → Appearance → Open logo editor** opens a local two-colour drawing tool. Choose **Save for Studio**, then **Import logo…**. The design follows your Accent and Panels colours.

Update both files in the game’s `plugins` folder before recording. Studio cannot recover display fields that were never captured. The nine resource packs are unchanged.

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

[Installation and controls](https://github.com/JunkSphere/castle-telemetry/blob/v0.7.4/START_HERE.md)

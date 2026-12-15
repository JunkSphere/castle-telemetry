## Castle Telemetry 0.7.5 for Windows

[Download the Windows essentials](https://github.com/JunkSphere/castle-telemetry/releases/download/v0.7.5/castle-telemetry-windows.zip)

Studio, recorder, artwork helper and nine resource packs for Windows.

## Changes since 0.7.4

- **Gameplay only** hides Studio annotations and retains the recorded HUD. **Hide labels** removes entity boxes and their lines while leaving health bars and other overlays in place. Both buttons preserve your individual display choices.
- Studio opens without a Command Prompt window, including when relaunched after an update.
- Damage and healing numbers use their recorded values. Studio no longer cycles through critical-hit artwork on ordinary hits.
- New recordings capture colour and opacity for individual placements, including dust, fades and hidden characters. The recorder ignores inactive transforms that could leave heads detached.
- Map titles use the alignment of the original text field. Studio restores the centred title on matching Vanilla and Troll Mod maps.
- Studio recognises both Troll Mod results panels. Missing text stays blank, with an explanation in the HUD readout.
- Hitboxes support rotated projectiles and checks with zero height. Unknown targeting conditions remain marked as conditional.
- Auto artwork handles duplicate level filenames and can rebuild level86 from the matching Troll Mod data folder.
- The Studio icon follows the selected colours. The logo editor is no longer included in Studio.

Update both files in the game’s `plugins` folder before recording. Rebuilding artwork can restore a missing level. It cannot recover text or opacity that the recorder never sampled. The nine resource packs are unchanged.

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

[Installation and controls](https://github.com/JunkSphere/castle-telemetry/blob/v0.7.5/START_HERE.md)

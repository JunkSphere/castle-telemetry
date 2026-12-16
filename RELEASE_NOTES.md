## Castle Telemetry 0.7.7 for Windows

[Download the Windows essentials](https://github.com/JunkSphere/castle-telemetry/releases/download/v0.7.7/castle-telemetry-windows.zip)

Studio, recorder, artwork helper and nine resource packs for Windows.

## Changes since 0.7.6

- **Playback** skips off-screen work, keeps frequently used shapes in memory and draws smaller masked areas. These changes also help when viewing the whole level.
- **Sounds** has a checkbox for each sound and an **All** checkbox for the filtered list. Select a sound and use the arrow keys to preview others while paused. **Match speed and pitch** lets music and effects follow playback speed from 0.25× to 8×. It is off by default.
- **Fit camera** follows the recorded camera, with the original aspect ratio. Drag or zoom to leave this view.
- **Open recording** lists local recordings by date, artwork status, size and estimated mod. Use **File Explorer** to browse directly. Open another tab with **+** or Ctrl+O. Each tab keeps its own position, zoom and selected actor.
- **Settings → Appearance** can reopen the previous recording on startup. This is on by default. Generating missing artwork on first open is optional and off by default.
- **Display** has expandable lists of the types recorded in the session, including splash magic. Switch a category off and on to show all its types. Select a label to hide all labels of that type.
- **Hitbox targets** can jump to the previous or next recorded attack check. Refracted support includes projectile bounds and lava geyser checks. Install the updated plugins to record the target’s geyser range and immunity. Studio marks width-only checks when the range is unknown.
- **Rendering** corrects shop prices, overlapping text and scenery, clipped text and animal orb shadows. The art panel can be made narrower.
- **Settings → Defaults** lists current and default values. Reset individual settings, filter shortcuts by assignment, maximise windows and choose from new colour schemes including Oak, Arcade and Venom. Changes to UI scale apply when you release the slider.
- **Studio updates** keeps the response buttons visible while the file list scrolls. The restart option reopens the current recording unless you untick it. **Check when Castle Crashers starts** works without a Steam launch option once both plugins are updated. If you use the optional Steam argument, Studio now verifies the clipboard copy.
- **Recorder** captures nested clips in active effects, including the fill and position of Refracted enemy health bars. Older recordings without those clips omit the mod’s bar. Studio’s separate health bar overlay remains available.

All nine resource packs are unchanged.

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

[Installation and controls](https://github.com/JunkSphere/castle-telemetry/blob/v0.7.7/START_HERE.md)

# Castle Telemetry

**[Download Castle Telemetry for Windows](https://github.com/JunkSphere/castle-telemetry/releases/latest/download/castle-telemetry-windows.zip)** · [All releases](https://github.com/JunkSphere/castle-telemetry/releases) · [0.7.7 features](RELEASE_NOTES.md) · [User guide](START_HERE.md) · [Build from source](BUILDING.md)

Analyse a Castle Crashers play session tick by tick.

The Windows ZIP contains Studio, the recorder, the artwork helper and nine resource packs.

## Features

- **Recording** — Local gameplay logs at 30 simulation ticks per second. Player names, inputs, entity attributes, ActionScript calls and RNG state.
- **Playback** — Timeline, scene selection, single-tick stepping, reverse playback and adjustable speed.
- **Display** — Level artwork, character animations, projectiles, effects, camera bounds, BSP lines, waypoints and hitboxes.
- **Inspection** — Tracking by entity ID or slot, changes within a tick, live values and graphs.
- **Analysis** — Damage, DPS, healing, critical hits, item drops, weapon stats, AI roles, slot inheritance and RNG coherence. Custom analysis scripts.
- **Resource packs** — Mod detection, sprite previews and optional sound playback.
- **File tools** — Artwork generation, interrupted log recovery, selection export, compact copies and file splitting.
- **Settings** — Recorder INI editor, keyboard shortcuts, colours, overlay styles, layout and shareable profiles.
- **Updates** — Manual checks and optional checks when Studio or Castle Crashers starts. Downloads require approval.

## Installation

1. Extract the Windows ZIP to a writable folder. Keep `resource_packs` beside Studio.
2. For recording, close Castle Crashers. With **cc-plugins** installed, copy both files from `plugins` into `CastleCrashers\plugins`. Leave the loader and any other plugins in place.
3. Play and exit normally. The recorder closes the log and starts the artwork helper. Studio can stay closed. Keep the same mod installed until the helper finishes.
4. Open `castle-telemetry-studio-v0.7.7.exe`. Select **Open recording** and choose the file ending in `-art.cctlog` from `CastleCrashers\telemetry-logs\with-artwork`.

The usual Steam plugin folder is `C:\Program Files (x86)\Steam\steamapps\common\CastleCrashers\plugins`. You only need Studio and its packs to inspect an existing artwork recording.

## Startup checks

In Studio, open **Check for updates** and tick **Check when Castle Crashers starts**. With both game plugins from 0.7.7 or later installed, the helper checks in the background even when Studio is closed or recording is disabled. It shows a notice if a newer release is available. Close the game and use Studio to approve and install updates.

## Opening recordings

In the **Sounds** panel, select a sound and use **Up** or **Down** to preview neighbouring sounds while paused. Untick a sound to mute it during playback. **All** changes every sound in the filtered list. Clear the search and filters first to change the whole list.

Enable **Sound playback** and **Match speed and pitch** to play music and effects at the timeline speed. Slow playback lowers the pitch and fast playback raises it. This option is off by default. Previews always play at 1×.

**Fit camera** follows and clips to the recorded camera. Empty margins preserve the aspect ratio. Drag or zoom to return to free movement.

Click an entity label and untick **Show labels for all** for its category. Re-enable the category in **Display → Entity labels**. Expand **Splash magic** or another display category to show or hide individual recorded types. Turning the category off and back on selects every type.

Select **Hitbox targets** to find the previous or next tick with an attack check. Enable **Show attack hitboxes** and turn off **Gameplay only** to see the bounds. An area describes where a check occurred. It does not prove that the target took damage. When a Refracted geyser check lacks the target’s range, Studio draws only the recorded width.

Use **Maximise window** for long lists. **Restore window size** returns to the previous dimensions and keeps your settings. **Settings → Defaults** shows current and default values. Tick **Changed only** to review your changes. Recording rules have their own reset buttons in the INI editor. Save the INI to apply changes on the next launch.

**Open recording** lists the game’s recordings newest first. A matching artwork copy and original share one entry. **Open original** selects the gameplay file. Choose **File Explorer** to browse elsewhere. The estimated mod uses available file fingerprints and installed resource packs. The full check runs when you open the recording.

Use **+** to open another recording in a tab. Switching tabs pauses playback. Use **Ctrl+Tab** to switch tabs, **Ctrl+Shift+Tab** to go back and **Ctrl+W** to close the active tab. Close tabs you no longer need to release their memory.

Under **Settings → Appearance**, **Reopen the previous recording** starts on. **Generate missing artwork on first open** starts off. With it on, Studio checks for an existing copy before generating one for a local game log. If Studio cannot verify the game files, select the matching data folder. You can also change this preference in **File → Auto artwork**.

## Recording settings

Open **File → Recording settings (INI)** in Studio. You can do this without opening a log. Check the path at the top. If necessary, choose the Castle Crashers game folder to load its installed INI or create one beside the recorder.

- **Standard rules** lists all 48 settings. Search by description or INI key. To stop logging, untick **Enable recording** and select **Save INI**. This leaves previous recordings alone.
- **Custom rules** lets you select properties from the vanilla reference or the current recording. You can also type names used by a mod. For example, add `wander_timer` to `properties` or `f_EnemyWalk` to `trace_functions`. Keep the default position and health fields. Each list accepts up to 16 names. Automatic discovery already looks for direct actor fields outside the list.
- **INI preview** shows the file that Studio will write. **Default INI** shows the original, commented example and lets you copy it. Expand **Differences from defaults** to compare any changed values.

Use **Save as** to create a separate file. The plugin reads `CastleCrashers\plugins\castle-telemetry.ini` when the game starts. Changes affect future recordings. The **Display** checklist only changes playback.

## Resource packs in 0.7.7

All mod packs reuse matching artwork and audio from Vanilla. The pack builder checks each resource against Vanilla and compares the bytes before omitting a duplicate. Keep Vanilla installed alongside your mod packs.

| Pack | Contents |
| --- | --- |
| Vanilla 3.3 | Base art, sound effects, music and reference data |
| BossR 2.0 | Additional artwork, audio and reference data. Studio shows recorded weapon stats. Some expected stats cannot be determined from the weapon ID alone. |
| Chaos Unleashed 4.0.7.4 | Additional artwork, audio where supplied and mod reference data |
| Crusades 2.1 | Additional artwork, audio and reference data |
| Industrial Prince Mod v5.1.5 | Additional artwork, audio where supplied and mod reference data |
| Locked Level 1 1.1 | Additional artwork, audio where supplied and mod reference data |
| Refracted 1.2.4 | Additional artwork, audio where supplied and mod reference data |
| Troll Mod 5.1.2 | Additional artwork, 62 sound effects, 33 music tracks, 145 level fingerprints and MAIN reference data |
| Vanilla+ 2.6.6.2 | Additional artwork, audio where supplied and mod reference data |

Packs supply reusable assets. Each run still records its own placements, frames and game events. **Resource packs → Save smaller copy** can link matching resources to installed packs. Keep the full original. Recipients need the same packs for a linked copy.

### Missing artwork or a crash

Keep the original `.cctlog` under `CastleCrashers\telemetry-logs`. If the capture was interrupted, use **File → Recover log** to make a separate copy. For a complete or recovered log, choose **File → Auto artwork** and select the matching `CastleCrashers\data` folder. Use the same mod files that were active during the session. A recording cannot recover an event that was never written.

### Privacy

Recording and review are local. Logs can contain player names, on-screen text and script data. Check a recording before sharing it.

## Development

### Artwork changes in the 0.7.8 preview

In **Positions → Art library → Art**, choose **Level** for scenery and skies or **HUD** for the game interface, screen filters and the pointing hand. A click selects artwork in the current tab. Double-click to select the frontmost visible piece across both tabs. Shift-click selects a shape inside a sprite. Right-click a row and tick **Disable all of this type** to hide every copy. Untick it to restore just the copies that were visible.

**Gameplay only** keeps the view in place. Use **Display → Entity labels** to show or hide labels by category. **Height guides** draw over the other overlays when enabled. **Off-screen arrows** start off and can be enabled under **Camera and guides**. This leaves the game’s own pointing hand alone.

Put the matching Vanilla and mod playback packs in `resource_packs/playback` beside Studio. Keep your regular packs for sound, mod detection and older recordings. On Windows, open Studio once after installing or moving it so the artwork helper can find this folder while Studio is closed.

Generate artwork from the original gameplay log with the matching game data. When all required resources match, the artwork copy keeps the gameplay and RNG streams plus a short list of resource hashes. Studio reconstructs and verifies the artwork each time the copy opens, which adds some loading time. When full reconstruction is unavailable during generation, the helper links matching shapes and embeds the remaining artwork. The accompanying report describes which method it used.

Everyone opening a linked copy needs the matching packs. Choose **Resource packs → Save self-contained copy** if you need a file that carries its own artwork. Sound playback still uses the regular packs. Keep your original gameplay log.

### Building the playback packs locally

Use Python 3.11 or newer with `zstandard==0.25.0`. Use a clean Vanilla data folder or ZIP and the supported Vanilla executable. The builder verifies the executable and reads its English text table once for all mods. It never runs the executable. Mods that change the executable are outside the supported scope.

```sh
python build-dependencies/build_playback.py --vanilla data.zip --exe castle.exe --mod refracted Refracted 1.2.4 refracted.zip --out resource_packs/playback
```

Repeat `--mod KEY NAME VERSION SOURCE` for more mods. Each mod reuses identical Vanilla pages. The resulting files contain game resources. Keep them local and out of the source repository.

### Source code

The [native recorder](castle-telemetry/) is a 32-bit Windows plugin. [Studio and the artwork helper](castle-telemetry-studio/) are 64-bit Rust applications. See [Building](BUILDING.md) for testing and packaging, and [Publishing](PUBLISHING.md) for the maintainer’s release checklist. The source tree contains generators for seven synthetic demonstrations. No recordings are checked into the repository. Keep game data, personal captures and compiled packs outside Git.

Original project code is under the [MIT licence](LICENSE). See [third-party notices](castle-telemetry-studio/THIRD_PARTY.md) and the native dependency licences under [third_party](castle-telemetry/third_party/). Game and mod assets have their own terms.

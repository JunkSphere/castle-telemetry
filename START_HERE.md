# Castle Telemetry 0.7.7 for Windows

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
4. Open `castle-telemetry-studio-v0.7.7.exe`. **Open recording** looks for the artwork folder first. Choose the file ending in `-art.cctlog` from `CastleCrashers\telemetry-logs\with-artwork`.

The default Steam plugin folder is `C:\Program Files (x86)\Steam\steamapps\common\CastleCrashers\plugins`. The recorder requires the loader. Studio can open an existing session without the game installed.

## Opening recordings

In the **Sounds** panel, select a sound and use **Up** or **Down** to preview neighbouring sounds while paused. Untick a sound to mute it during playback. **All** changes every sound in the filtered list. Clear the search and filters first to change the whole list.

Enable **Sound playback** and **Match speed and pitch** to play music and effects at the timeline speed. Slow playback lowers the pitch and fast playback raises it. This option is off by default. Previews always play at 1×.

**Open recording** lists the game’s recordings newest first. A matching artwork copy and original share one entry. **Open original** selects the gameplay file. Choose **File Explorer** to browse elsewhere. The estimated mod uses available file fingerprints and installed resource packs. The full check runs when you open the recording.

Use **+** to open another recording in a tab. Switching tabs pauses playback. Use **Ctrl+Tab** to switch tabs, **Ctrl+Shift+Tab** to go back and **Ctrl+W** to close the active tab. Close tabs you no longer need to release their memory.

Under **Settings → Appearance**, **Reopen the previous recording** starts on. **Generate missing artwork on first open** starts off. With it on, Studio checks for an existing copy before generating one for a local game log. If Studio cannot verify the game files, select the matching data folder. You can also change this preference in **File → Auto artwork**.

## Recording settings

Open **File → Recording settings (INI)** in Studio. You can do this without opening a log. Check the path at the top. If necessary, choose the Castle Crashers game folder to load its installed INI or create one beside the recorder.

- **Standard rules** lists all 48 settings. Search by description or INI key. To stop logging, untick **Enable recording** and select **Save INI**. This leaves previous recordings alone.
- **Custom rules** lets you select properties from the vanilla reference or the current recording. You can also type names used by a mod. For example, add `wander_timer` to `properties` or `f_EnemyWalk` to `trace_functions`. Keep the default position and health fields. Each list accepts up to 16 names. Automatic discovery already looks for direct actor fields outside the list.
- **INI preview** shows the file that Studio will write. **Default INI** shows the original, commented example and lets you copy it. Expand **Differences from defaults** to compare any changed values.

Use **Save as** to create a separate file. The plugin reads `CastleCrashers\plugins\castle-telemetry.ini` when the game starts. Changes affect future recordings. The **Display** checklist only changes playback.

## Recordings and artwork

To stop recording by hand, close the game and set `enabled=0` in the `[telemetry]` section of `CastleCrashers\plugins\castle-telemetry.ini`. If there is no INI, create it beside the DLL with just these lines.

```ini
[telemetry]
enabled=0
```

Set `enabled=1` to record again on the next launch. This does not change existing recordings or the optional game startup check.

- `telemetry-logs\*.cctlog` contains the recorded events.
- `telemetry-logs\with-artwork\*-art.cctlog` contains the same gameplay with the available artwork. Open this copy for playback.
- `telemetry-logs\with-artwork\*-art.txt` lists the artwork processed and any skipped files.

Artwork generation runs after a normal exit with `auto_artwork=1` and the matching helper installed. The helper reads the game’s `data` folder. Large sessions may take longer to process.

When opening a log without artwork, select **Open artwork copy** to switch to the matching file. If it is still processing, leave the window open. To hide the reminder, tick **do not show this again**. To restore it, open **Settings → Appearance** and enable the artwork reminder.

If the game crashed, use **File → Recover log**. Studio saves a separate copy and reports the last recoverable tick. To add missing artwork to a complete or recovered log, use **File → Auto artwork** and select the `CastleCrashers\data` folder used for the session. Keep the original.

## Controls

**Fit camera** follows and clips to the recorded camera. Empty margins preserve the aspect ratio. Drag or zoom to return to free movement.

In **Display → Entity labels**, choose **Show all**, **Hide all** or tick individual categories. To see only player labels, choose **Hide all** and tick **Players**. You can also click a label and untick **Show labels for all** for its category. These choices leave sprites and health bars unchanged.

Expand **Splash magic** or another display category to show or hide individual recorded types. Turning the category off and back on selects every type.

Select **Hitbox targets** to find the previous or next tick with an attack check. Enable **Show attack hitboxes** and turn off **Gameplay only** to see the bounds. An area describes where a check occurred. It does not prove that the target took damage. When a Refracted geyser check lacks the target’s range, Studio draws only the recorded width.

Use **Maximise window** for long lists. **Restore window size** returns to the previous dimensions and keeps your settings. **Settings → Defaults** shows current and default values. Tick **Changed only** to review your changes. Recording rules have their own reset buttons in the INI editor. Save the INI to apply changes on the next launch.

New profiles show only camera bounds and health bars over gameplay. Existing profiles retain their display settings.

If the recorder reports a capture flag, select **Inspect details** on the timeline. This pauses playback and explains the selected tick. A missing gameplay world is normal during loading and on menu screens. Dropped frames measure playback separately.

When you seek past a music request, use **Sounds > Go to music start** and press Space. Sound playback must be on. With **Match speed and pitch** off, music and effects are muted above 1×.

Above the Positions view, **Gameplay only** hides Studio annotations while keeping the game's HUD and the same camera framing. Turn it off to see your chosen annotations again. In **Settings → Shortcuts**, you can assign keys for gameplay only, all labels or individual label categories.

| Action | Default control |
| --- | --- |
| Play or pause | Space |
| Step back or forward | Left or Right |
| Play backwards or forwards | Hold Left or Right |
| Pan or zoom | Drag or scroll |
| Inspect an entity | Select its label |
| Select a scene | Scene visit |

**Display** controls visibility. **Inspect** shows the selected entity. **Analysis** uses the current scene or a selected tick range. **Sounds** includes optional playback. **Settings** contains key bindings and colour schemes.

## Recorded display and overlays

The item wheel and HUD use the values captured from the game’s text fields on that tick. A missing reading leaves the field blank. You can check inventory and other internal attributes in **Inspect**. The optional **HP telemetry overlay** shows internal health separately.

**Overlays** stays open while you change several options. Click outside to close it. Sound preferences are saved automatically.

## Artwork in the 0.7.8 preview

In **Positions → Art library → Art**, choose **Level** for scenery and skies or **HUD** for the game interface, screen filters and the pointing hand. A click selects artwork in the current tab. Double-click to select the frontmost visible piece across both tabs. Shift-click selects a shape inside a sprite. Right-click a row and tick **Disable all of this type** to hide every copy. Untick it to restore just the copies that were visible.

**Gameplay only** keeps the view in place. Use **Display → Entity labels** to show or hide labels by category. **Height guides** draw over the other overlays when enabled. **Off-screen arrows** start off and can be enabled under **Camera and guides**. This leaves the game’s own pointing hand alone.

Put the matching Vanilla and mod playback packs in `resource_packs/playback` beside Studio. Keep your regular packs for sound, mod detection and older recordings. On Windows, open Studio once after installing or moving it so the artwork helper can find this folder while Studio is closed.

Generate artwork from the original gameplay log with the matching game data. When all required resources match, the artwork copy keeps the gameplay and RNG streams plus a short list of resource hashes. Studio reconstructs and verifies the artwork each time the copy opens, which adds some loading time. When full reconstruction is unavailable during generation, the helper links matching shapes and embeds the remaining artwork. The accompanying report describes which method it used.

Everyone opening a linked copy needs the matching packs. Choose **Resource packs → Save self-contained copy** if you need a file that carries its own artwork. Sound playback still uses the regular packs. Keep your original gameplay log.

## Sharing

**Export selection** saves a tick range. **Split for sharing** divides a recording into parts. The default maximum is 19,000,000 bytes per part. Keep all parts together and open any one of them.

**Resource packs → Save smaller copy** removes matching embedded resources from the copy. The recipient needs the listed packs. Sound playback uses installed packs. Keep the full recording.

Recordings can include player names, text and script data. Check the contents before sharing.

## Optional Windows updates

Select **Check for updates** in Studio. Both startup checks are off by default. You can enable either one independently.

- In Studio, tick **Check when Studio starts and ask before updating** to see a prompt when updates are available.
- To check when the game starts, install both game plugins from 0.7.7 or later and tick **Check when Castle Crashers starts**. This setting applies to your Windows account.

The helper checks for a newer release in the background, even when Studio is closed or recording is disabled. If it finds one, it displays a notice. No update is installed while you play.

1. Close Castle Crashers and wait for the artwork helper to finish. Pause Studio playback and finish any file operations.
2. Select **Check for updates**. To include the installed plugins, select **Choose game plugins folder…** and choose `CastleCrashers\plugins` beside `castle.exe`. The folder must already contain one matching recorder DLL and helper. Studio remembers it until you select **Stop updating the game folder**.
3. Review the file paths and download size. Click **Download and install** to proceed, or **Not now** to cancel. Keep Studio open while it installs.
4. Select **Restart Studio**. Untick **Reopen current recording** for a single restart without a recording. If you use a shortcut, point it to the new versioned EXE.

Checks fetch release information from [GitHub](https://github.com/JunkSphere/castle-telemetry/releases/latest). No recordings, player names, local paths or settings are sent. Studio verifies the file index and changed files using SHA-256. It requests only the changed sections of the ZIP where possible. The server may send the entire ZIP.

Studio leaves your INI files, loader, unrelated plugins, custom packs, game data and recordings in place. It keeps temporary copies until installation succeeds so it can restore replaced files if installation fails. Tick **Keep backups after updating** to retain copies in `telemetry-update-backups` for manual recovery. This is off by default. Existing backups stay in place. The first update from 0.7.5 still uses that version’s backup settings.

Keep Studio in a separate writable folder. If Windows blocks changes to the game folder, select **Stop updating the game folder**, update Studio and copy the new plugin pair by hand. Studio does not request administrator rights.

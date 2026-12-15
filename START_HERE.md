# Castle Telemetry 0.7.4 for Windows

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

## Installation

1. Extract the Windows ZIP to a writable folder. Keep `resource_packs` beside Studio.
2. For recording, close Castle Crashers. With **cc-plugins** installed, copy both files from `plugins` into `CastleCrashers\plugins`. Leave the loader and any other plugins in place.
3. Play and exit normally. The recorder closes the log and starts the artwork helper. Studio can stay closed. Keep the same mod installed until the helper finishes.
4. Open `castle-telemetry-studio-v0.7.4.exe`. Select **Open recording** and choose the file ending in `-art.cctlog` from `CastleCrashers\telemetry-logs\with-artwork`.

The default Steam plugin folder is `C:\Program Files (x86)\Steam\steamapps\common\CastleCrashers\plugins`. The recorder requires the loader. Studio can open an existing session without the game installed.

## Recordings and artwork

- `telemetry-logs\*.cctlog` contains the recorded events.
- `telemetry-logs\with-artwork\*-art.cctlog` contains the same gameplay with the available artwork. Open this copy for playback.
- `telemetry-logs\with-artwork\*-art.txt` lists the artwork processed and any skipped files.

Artwork generation runs after a normal exit with `auto_artwork=1` and the matching helper installed. The helper reads the game’s `data` folder. Large sessions may take longer to process.

When opening a log without artwork, select **Open artwork copy** to switch to the matching file. If it is still processing, leave the window open. To hide the reminder, tick **do not show this again**. To restore it, open **Settings → Appearance** and enable the artwork reminder.

If the game crashed, use **File → Recover log**. Studio saves a separate copy and reports the last recoverable tick. To add missing artwork to a complete or recovered log, use **File → Auto artwork** and select the `CastleCrashers\data` folder used for the session. Keep the original.

## Controls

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

**Overlays** stays open while you change several options. Click outside to close it. Sound playback mutes automatically above 1×. Your sound preference is retained.

## Custom logo

1. Choose **Settings → Appearance → Open logo editor**. The editor runs locally in your browser.
2. Draw lines and shapes. Use **Save for Studio** to download the mask. Keep an editable project copy if you want to change the design later.
3. Choose **Import logo…** in Studio and select the mask PNG. The welcome screen and running window use the Accent and Panels colours. The icon on the EXE in File Explorer stays blue.
4. Use **Reset logo** to return to the square. Settings profiles include your imported design.

## Sharing

**Export selection** saves a tick range. **Split for sharing** divides a recording into parts. The default maximum is 19,000,000 bytes per part. Keep all parts together and open any one of them.

**Resource packs → Save smaller copy** removes matching embedded resources from the copy. The recipient needs the listed packs. Sound playback uses installed packs. Keep the full recording.

Recordings can include player names, text and script data. Check the contents before sharing.

## Optional Windows updates

1. Use **Check for updates** in Studio. By default Studio checks only when asked. Tick **Check at startup and ask before updating** to check in the background when opening Studio. Startup checks prompt only if there are changes. A manual check also displays connection errors.
2. To update an existing game installation, choose **Choose game plugins folder…** and select `CastleCrashers\plugins` beside `castle.exe`. Keep exactly one matching versioned recorder DLL and artwork helper there. This selection persists until **Stop updating the game folder** is used. A new game installation needs its first pair copied by hand.
3. Review the paths and download size before pressing **Download and install**. **Not now** leaves the installation alone. Close Castle Crashers, let the helper finish, pause playback and finish any file operation first. Keep Studio open while it installs.
4. **Restart Studio** loads the new files. Keep the versioned EXE name. If you made a shortcut, point it to the new version. Save any session work before restarting.

Checks contact the public `JunkSphere/castle-telemetry` release on GitHub. The requests contain no recordings, names, local paths or settings. Recording, artwork preparation and replay work offline. The check retrieves release information and verifies the file index against GitHub’s SHA-256 digest. Downloads of the program and packs require approval. Studio requests just the changed sections when possible. A server that returns a full ZIP may require the whole download.

The standard portable installation includes the Studio EXE, two plugin copies, official resource packs and notices. New official packs are offered with a release. The updater leaves custom packs, other plugins, the loader, INI files, game data and recordings in place. It stages and verifies files before installing and keeps previous files as `.bak` in `telemetry-update-backups` under the relevant installation root. If installation fails, it attempts to restore moved files. After a power loss, check those folders and the installed version numbers before starting the game. Keep a single matching pair in the game’s plugins folder.

Keep Studio in a separate writable folder. Windows may prevent writing to the game’s plugins folder. In that case, turn off game folder updates, update Studio, then copy the pair by hand using File Explorer. Studio does not elevate itself.

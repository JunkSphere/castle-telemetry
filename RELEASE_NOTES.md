## Castle Telemetry 0.7.1 for Windows

[Download the Windows essentials](https://github.com/JunkSphere/castle-telemetry/releases/download/v0.7.1/castle-telemetry-windows.zip)

This is the complete player download. It includes Studio, the recording DLL, the artwork helper and four resource packs. No compiler or separate pack download is required.

### Installation

1. Close Castle Crashers. Extract the ZIP to a fresh folder outside the game. Keep `resource_packs` beside the Studio EXE.
2. If you already have the cc-plugins loader, remove the previous Castle Telemetry DLL and helper from the game's `plugins` folder. Copy the two files from the new `plugins` folder into it. Keep the loader, other plugins and any existing INI. A loader is required for recording.
3. Play a level and exit normally. Give the helper time to finish before changing mods. In Studio, open the `-art.cctlog` in `CastleCrashers\telemetry-logs\ready`.

### Changes

- Open or recover a recording from the new start screen. File operations, exports, sharing and display controls are grouped by task. Small windows use compact menus.
- **Resource packs** reads the names and versions stored in the packs. This release ships with Vanilla 3.3, Troll Mod 5.1.2, BossR 2.0 and Crusades 2.1.
- **Check for updates** shows the proposed file changes first. Optional startup checks ask before downloading. You can also select your existing game plugins folder to update the recorder and artwork helper. The updater keeps backups.
- For the first upgrade to 0.7.1, use the Windows ZIP. Only Studio needs the update index. Recording and replay still work offline.

### Known limits

Troll Mod includes additional artwork without a custom audio bank or level profile. BossR has conditional weapon assignments, so a full reference table is unavailable. Keep the original recording when making smaller linked copies. Review names and captured text before sharing logs.

# Castle Telemetry for Windows

Record Castle Crashers sessions, replay a fight one tick at a time and share selected scenes. Studio can open recordings without the game installed.

[Installation and controls](START_HERE.md) · [Feature guide](FEATURES.md) · [Changelog](CHANGELOG.md) · [All releases](https://github.com/JunkSphere/castle-telemetry/releases)

## Install or update

**New installation** — Download only `castle-telemetry-setup.exe`. It includes Studio, the official resource packs and the optional recorder. Choose **Studio only** to watch recordings. To record, select **Studio and game recorder** and choose the folder containing `castle.exe`.

**Updating from 0.9.4–1.1.4** — Close Castle Crashers, open **Resource packs → Check for updates** in Studio and choose **Download and install**. Leave **Update game plugins** ticked to give new recordings shorter filenames the next time you start the game. Studio keeps your settings and existing recordings. If Studio uses the old default folder, close the updated Studio once with the game closed to finish renaming it.

**Updating from 0.9.0–0.9.3** — Close Studio, Castle Crashers and the artwork helper. Run Setup and select **Update this installation**. If you record, leave **Update game plugins** ticked so Setup can move the recorder and helper to their new filenames.

<details>
<summary>Installation folders, existing settings and removal</summary>

Setup puts the recorder in `plugins` and its helper in `CastleTelemetry` under the game folder. Leave the loader selected to install `dinput8.dll` if missing. Setup keeps an existing loader. Uninstalling leaves `dinput8.dll` in place for other mods, including the ping plugin.

A fresh installation resets Studio preferences. Installing the recorder resets its INI, so back up customised settings first. Uninstall keeps recordings by default. Check the displayed folder before choosing to delete any recordings.

</details>

<details>
<summary>If the game or artwork helper blocks an update</summary>

When upgrading from 0.9.4–0.9.6, look for a **Castle Telemetry updates** window and let any artwork jobs finish. If Castle Crashers is closed and the old helper is stuck, end that helper in **Task Manager → Details** and retry.

When the optional game startup check finds an update while Studio is open, **Studio updates ↑** appears in the toolbar. Select it when you are ready to review the update. The helper leaves the game in focus. To get this behaviour, keep **Update game plugins** ticked when updating from a version before 1.0.1. If [the launch issue](https://github.com/JunkSphere/castle-telemetry/issues/2) persists, untick **Check when Castle Crashers starts** and check manually in Studio.

</details>

## Recording and sharing

Keep the default **Log** (`.cctlog`) for analysis. It preserves random number draws, actor data and the order of changes within each tick. You can export a smaller Demo later. **Split for sharing** defaults to 20 MiB per part, including the header. Updates and repairs keep your saved limit.

**Before you share**, check player names, private text and mod permissions. Even a short Log selection can include complete scripts. Embedded artwork may also contain code.

<details>
<summary>Demo formats, linked code and compatible Studio versions</summary>

**Demo** (`.cctdemo`) keeps individual event timestamps but omits RNG draws and ordered property changes. **Reduced Demo** also omits some timestamps for drawing updates, function calls, camera samples and player names. Both Demo modes are a work in progress. Some characters, effects or animations may be missing or look wrong. Keep the original Log because you cannot restore omitted data.

| To open or inspect | Minimum Studio version |
| --- | --- |
| Demos and standard compressed copies | 0.9.2 |
| Pack links to the newer Frost King teleport frames | 0.9.5 |
| Recorded scripts and newer linked artwork | 0.9.7 |
| Maximum compression and Vanilla script links | 0.9.9 |
| Mod script links | 1.0.0 |

Saving a standard compressed copy of a Log that used maximum compression can still require Studio 0.9.9. With **Save with linked code…**, recipients need the matching playback packs to read linked scripts. Without them they can still play the recording.

</details>

<!-- version-history -->

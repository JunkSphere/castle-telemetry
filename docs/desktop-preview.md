# Castle Telemetry for Linux and macOS

**Experimental portable builds** · [Linux 1.1.1 and checksum](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.1.1-desktop.1) · [1.0.2 bundles and checksums](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.0.2-desktop.2)

| System | Full download (1.0.2) | Studio only |
| --- | --- | --- |
| Linux x86-64 | [Studio, packs and plugins (.tar.gz)](https://github.com/JunkSphere/castle-telemetry/releases/download/v1.0.2-desktop.2/castle-telemetry-v1.0.2-linux-x86_64.tar.gz) | [1.1.1 viewer (.tar.gz)](https://github.com/JunkSphere/castle-telemetry/releases/download/v1.1.1-desktop.1/castle-telemetry-studio-v1.1.1-linux-x86_64.tar.gz) |
| macOS on Intel | [Studio, packs and plugins (.zip)](https://github.com/JunkSphere/castle-telemetry/releases/download/v1.0.2-desktop.2/castle-telemetry-v1.0.2-macos-x86_64.zip) | [1.0.2 viewer (.zip)](https://github.com/JunkSphere/castle-telemetry/releases/download/v1.0.2-desktop.1/castle-telemetry-studio-v1.0.2-macos-x86_64.zip) |

**To watch a recording**, use the [Linux terminal installer](#linux-x86-64) or extract a portable archive and open Studio. You can replay, inspect, analyse and export recordings without installing the game. The full downloads include all 18 resource packs and a sample recording. The archives are portable.

**To record a session**, follow the [optional recorder instructions](#record-a-session-experimental). The recorder and helper are Windows binaries. Recording with Proton or Wine is unverified. The native macOS game cannot load the Windows plugin. Native Studio supports inspection of sound requests but has no audio playback or in-app updater.

## Open Studio

### Linux x86-64

**Install from the terminal.** With Python 3.10 or newer and curl installed, run the following command as your normal user. You can [review the installer](../install-linux.py) first.

```sh
curl -fsSL https://raw.githubusercontent.com/JunkSphere/castle-telemetry/main/install-linux.py | python3 -
```

Open **Castle Telemetry Studio** from your applications menu or run `~/.local/bin/castle-telemetry-studio`. The installer selects the latest published native Linux x86-64 viewer and the official packs from the latest stable release. It leaves the game and its plugins alone. You do not need Wine, Proton or administrator privileges.

Run the same command again to update Studio and refresh the packs. The installer verifies the Studio archive and each pack against its published checksum and skips matching files. It replaces the earlier official Troll Mod 5.1.2 playback pack after verifying both versions. If another file has the same name, the installer stops so you can move it aside. Custom packs and recordings are kept. See [pack locations](#resource-packs-and-checksums) if you use a custom folder.

**Portable alternative.** Download the [1.1.1 viewer](https://github.com/JunkSphere/castle-telemetry/releases/download/v1.1.1-desktop.1/castle-telemetry-studio-v1.1.1-linux-x86_64.tar.gz) and its [checksum](https://github.com/JunkSphere/castle-telemetry/releases/download/v1.1.1-desktop.1/castle-telemetry-studio-v1.1.1-linux-x86_64.tar.gz.sha256) into the same folder. Run these commands there to verify the archive and open the sample Log. The viewer archive omits the packs and recorder. If you already have packs, keep `resource_packs` beside the executable or use the [user pack folder](#resource-packs-and-checksums).

```sh
sha256sum -c castle-telemetry-studio-v1.1.1-linux-x86_64.tar.gz.sha256
tar -xzf castle-telemetry-studio-v1.1.1-linux-x86_64.tar.gz
cd Castle-Telemetry-Studio
./castle-telemetry-studio examples/synthetic-scene-art-demo.cctlog
```

The reference system is Ubuntu 24.04 with an X11 or Wayland desktop and OpenGL. For X11, install `libxkbcommon-x11-0` if it is missing. If the file picker is unavailable, drop a file onto Studio or pass its path on the command line.

### macOS on Intel

Expand the ZIP in Finder. Open **Castle Telemetry Studio.app**. You can move the app to Applications. The full download keeps its packs inside the signed app. Leave the app contents intact.

The app has an ad hoc signature for build verification. It has no Apple Developer ID signature or notarisation, so macOS may block the download. Leave system protections enabled. See the [Apple silicon verification issue](https://github.com/JunkSphere/castle-telemetry/issues/6) for native build and playback checks.

### Try a Log

Open your own recording or drop `examples/synthetic-scene-art-demo.cctlog` from a portable archive onto Studio. Use **Space** to play or pause, **Left** and **Right** to step, and the timeline to seek. For a split recording, put all the parts in one folder and open any part. If **Faster playback** appears, select **Extract for playback…** for a faster local copy. Select **Open as is** to split the original compressed file for sharing.

## Record a session (experimental)

Use the **1.0.2 full download** and the supported [Windows game executable](https://github.com/JunkSphere/castle-telemetry/blob/v1.0.2/castle-telemetry/README.md#supported-executable). On Linux, run the Windows game through Steam Proton. On macOS, you need a Wine environment that can run the Windows game. The recorder is 32-bit and its artwork helper is 64-bit. Native Studio can remain closed.

1. Launch the game once without the recorder to check it works, then close it. Find the game folder containing `castle.exe`. In Steam, use **Castle Crashers → Properties → Installed Files → Browse**. For Wine, use the game folder inside the same environment where you play.
2. Open `Windows-recorder` in the extracted download. If the game already has `dinput8.dll` beside `castle.exe`, **keep it**. The ping mod uses the same loader. Only if the loader is missing, copy `cc-plugins/dinput8.dll` beside `castle.exe`.
3. Open the game's `plugins` folder or create it. Move any earlier Castle Telemetry recorder DLL and matching helper out of that folder. Keep all other plugins, including `cc-ping.dll`. If you already use a Windows Setup installation, update it through Windows instead of mixing the two layouts.
4. From `Windows-recorder/plugins`, copy `castle-telemetry-v1.0.2.dll` and `castle-telemetry-art-v1.0.2.exe` into the game's `plugins` folder. Keep both filenames unchanged. Copy `castle-telemetry.ini` there only if you do not already have one. The supplied INI records a full Log by default.
5. Play a short session and exit normally. Look for a new `.cctlog` in `telemetry-logs` beside `castle.exe`. Open it in Studio and check that the gameplay timeline advances. A diagnostic file alone does not confirm successful capture.

### If no Log appears

- If the ping plugin already loads, keep the working loader settings. Check that only one Castle Telemetry recorder DLL is present. For a full Log, check that the INI has `enabled=1`, `diagnostic_only=0` and `demo=0`. If you previously chose a custom recording folder, look there for the Log.
- If the loader is being ignored under Proton, save your existing launch options first. For a game with no other launch options, try `WINEDLLOVERRIDES="dinput8=n,b" %command%` under **Properties → General → Launch Options**. This asks Wine to try the game folder's DLL first. For Wine on macOS, the corresponding per-game library preference for `dinput8` is **native, then builtin**. See [Proton launch options](https://github.com/ValveSoftware/Proton#runtime-config-options) and [Wine DLL load order](https://manpages.debian.org/bookworm/wine/wine.1.en.html#WINEDLLOVERRIDES).
- To undo the test, close the game, move the two versioned Castle Telemetry files out of `plugins` and restore any launch settings you changed. Keep `dinput8.dll`, other plugins and your recordings. You can also disable recording by setting `enabled=0` in the INI.
- [Report a problem](https://github.com/JunkSphere/castle-telemetry/issues/new) with your OS, Proton or Wine version and whether the game launched and wrote a playable Log. Check player names and embedded mod code before sharing any recording.

## Resource packs and checksums

Existing user pack folders take priority over the included packs. If you already have one, copy any missing packs there. On Linux the default is `~/.local/share/castletelemetrystudio/resource_packs` when `XDG_DATA_HOME` is unset. On macOS it is `~/Library/Application Support/org.CastleCrashersCommunity.CastleTelemetryStudio/resource_packs`. An absolute `CT_PACK_DIR` setting takes precedence over both.

To verify a full archive, save its matching `.sha256` file in the same folder. On Linux run `sha256sum -c castle-telemetry-v1.0.2-linux-x86_64.tar.gz.sha256`. On macOS run `shasum -a 256 -c castle-telemetry-v1.0.2-macos-x86_64.zip.sha256`.

[Feature guide](https://github.com/JunkSphere/castle-telemetry/blob/main/FEATURES.md) · [Windows release](https://github.com/JunkSphere/castle-telemetry/releases/latest) · [Older Studio-only archives](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.0.2-desktop.1)

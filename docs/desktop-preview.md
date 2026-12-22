# Castle Telemetry Studio 1.0.2 for Linux and macOS

**Experimental downloads** · [Linux x86-64](https://github.com/JunkSphere/castle-telemetry/releases/download/v1.0.2-desktop.1/castle-telemetry-studio-v1.0.2-linux-x86_64.tar.gz) · [macOS (Intel)](https://github.com/JunkSphere/castle-telemetry/releases/download/v1.0.2-desktop.1/castle-telemetry-studio-v1.0.2-macos-x86_64.zip) · [Checksums and release notes](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.0.2-desktop.1)

Use Studio to replay, analyse and export existing recordings. These builds can display sound requests and jump to their ticks. Recording new sessions, automatic artwork capture, audio playback, the installer and in-app updates require Windows.

## Start Studio

Download the archive for your system above. To verify the download, save its matching `.sha256` file in the same folder. The example recording works without Castle Crashers or resource packs.

### Linux x86-64

The reference system is Ubuntu 24.04 with an X11 or Wayland desktop, an OpenGL driver and a desktop file picker. For X11, make sure the XKB keyboard library is installed (on Ubuntu, `sudo apt install libxkbcommon-x11-0`). In the download folder, check the archive, extract it and open the example.

```sh
sha256sum -c castle-telemetry-studio-v1.0.2-linux-x86_64.tar.gz.sha256
tar -xzf castle-telemetry-studio-v1.0.2-linux-x86_64.tar.gz
cd Castle-Telemetry-Studio
./castle-telemetry-studio examples/synthetic-scene-art-demo.cctlog
```

Run `./castle-telemetry-studio` without arguments to open the viewer. Keep the whole extracted folder together. If the file picker is unavailable, drop a recording onto Studio or pass its path on the command line.

### macOS

The available ZIP is for **Intel Macs**. Check **Apple menu → About This Mac** if you are unsure which Mac you have. A native Apple silicon build is still awaiting [verification](https://github.com/JunkSphere/castle-telemetry/issues/6).

To verify the ZIP, run `shasum -a 256 -c *-macos-*.zip.sha256` from the download folder. Expand the ZIP in Finder. Open **Castle Telemetry Studio.app** and drop the bundled recording from the adjacent **examples** folder into its window. You can move the app to Applications separately.

These builds have an ad hoc signature for build verification. They have no Developer ID signature or Apple notarisation. macOS may block the downloaded app. Leave system protections enabled. Developers can also build from the reviewed source.

## Try playback and sharing

The bundled example contains 300 ticks and two scenes with original sample artwork. You can use it without a game installation.

Use **G** to toggle full screen for Studio or **F** to toggle full screen for playback. Press Space to play or pause, use the arrow keys to step and click the timeline to seek. Try **Export → Save as Demo…** or **Save as Reduced Demo…** and open the copy. Keep the original Log if you need subtick writes, full event timing or RNG draws. To open split files, keep all the parts together and open any one.

### Resource packs

Embedded recordings carry their own artwork. Other recordings can need matching packs to display the original art. Packs are separate from these downloads. Use your existing Studio packs, or extract only the `resource_packs` folder from the [official Windows 1.0.2 ZIP](https://github.com/JunkSphere/castle-telemetry/releases/download/v1.0.2/castle-telemetry-windows.zip). No Windows executable is needed. Keep the pack filenames intact.

- Linux defaults to `~/.local/share/castletelemetrystudio/resource_packs` when XDG_DATA_HOME is unset. A portable copy can also use `resource_packs` beside the executable.
- macOS uses `~/Library/Application Support/org.CastleCrashersCommunity.CastleTelemetryStudio/resource_packs`. Keep your packs outside the signed app.
- An absolute `CT_PACK_DIR` environment variable on launch takes precedence. An existing per-user directory takes precedence over bundled or portable packs.

## Reproduce the checks

From the repository root, install Rust as pinned in `.github/workflows/desktop-preview.yml`, Python 3.11 or newer and a C++17 compiler. On Linux install the development libraries listed in that workflow. On macOS use Xcode Command Line Tools. Run these commands in a desktop session.

```sh
cd castle-telemetry-studio
cargo build --locked --release --bin castle-telemetry-studio
bin=target/release/castle-telemetry-studio
python3 ../build-dependencies/make_examples.py "$bin"
cargo test --locked --release --lib --bin castle-telemetry-studio
sample=examples/synthetic-scene-art-demo.cctlog
python3 ../build-dependencies/check_desktop.py "$bin" "$sample"
"$bin" check-desktop "$sample"
```

The workflow also checks architecture, permissions and file contents after packaging. It runs the playback and export checks using the unpacked executable. A passing workflow covers the specified runners. It cannot certify every graphics driver, desktop file picker or downloaded application's first launch under macOS Gatekeeper.

## Sharing across operating systems

Logs use the same format on Windows, Linux and macOS. No conversion is needed when changing platforms. Keep all parts together. A recording that references external artwork needs the matching packs on the receiving machine too.

The desktop workflow exchanges test recordings between Windows and the available preview builds. Each reader checks the original gameplay and RNG bytes, subtick writes, embedded images, both compression levels, Demo timing and exact reassembly of the split Log.

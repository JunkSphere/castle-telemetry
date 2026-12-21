# Castle Telemetry Studio desktop preview

This development build is for opening, replaying, analysing and sharing existing recordings. The Windows release is separate. The game recorder, automatic artwork helper, installer and update service are Windows-only. You can inspect sound requests and jump to their ticks here. Audio playback is unavailable.

## Start Studio

Open [Studio desktop previews](https://github.com/JunkSphere/castle-telemetry/actions/workflows/desktop-preview.yml) on GitHub Actions. Sign in and select a run where the job for your platform passed. Download its **Studio-preview** artifact. Jobs for other platforms can finish separately. Extract the outer artifact ZIP first. It contains a distribution archive and its SHA-256 checksum. From that folder, run the commands for your system.

### Linux x86-64

The reference system is Ubuntu 24.04 with an X11 or Wayland desktop, an OpenGL driver and a desktop file picker. For X11, make sure the XKB keyboard library is installed (on Ubuntu, `sudo apt install libxkbcommon-x11-0`). Check the archive, extract it and open the bundled example.

```sh
sha256sum -c *-linux-x86_64.tar.gz.sha256
tar -xzf *-linux-x86_64.tar.gz
cd Castle-Telemetry-Studio
./castle-telemetry-studio examples/synthetic-scene-art-demo.cctlog
```

Run `./castle-telemetry-studio` without arguments to open the viewer. Keep the whole extracted folder together. If the file picker is unavailable on your desktop, drop a recording onto Studio or pass its path on the command line.

### macOS

Choose **macos-arm64** for Apple silicon or **macos-x86_64** for an Intel Mac. Check the archive with `shasum -a 256 -c *-macos-*.zip.sha256`. Expand the inner ZIP in Finder. Open **Castle Telemetry Studio.app** and drop the bundled example from the adjacent **examples** folder into its window. The app can move to Applications without the example.

These preview apps have an ad hoc signature for build verification. They have no Developer ID signature or Apple notarisation. macOS may block downloaded copies. Leave system protections enabled. Building locally from the reviewed source is an option for developers.

## Try playback and sharing

The bundled example contains 300 ticks and two scenes with original sample artwork. [Follow the illustrated tutorial](https://github.com/JunkSphere/castle-telemetry/blob/main/castle-telemetry-studio/docs/first-clip.md) to inspect an actor and save the first scene.

You can use it without a game installation. Use **G** to toggle full screen for Studio or **F** to toggle full screen for playback. Press Space to play or pause, use the arrow keys to step and click the timeline to seek. Try **Export → Save as Demo…** or **Save as Reduced Demo…** and open the copy. Keep the original Log if you need subtick writes, full event timing or RNG draws. To open split files, keep all the parts together and open any one.

### Resource packs

Embedded recordings carry their own artwork. Other recordings can need matching packs to display the original art. Packs are separate from these downloads. Use your existing Studio packs, or extract only the `resource_packs` folder of `castle-telemetry-windows.zip` from the project's official GitHub release. No Windows executable is needed. Keep the pack filenames intact.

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

The desktop workflow exchanges test recordings among the published Windows version and all three native preview targets. Each reader checks the original gameplay and RNG bytes, subtick writes, embedded images, both compression levels, Demo timing and exact reassembly of the split Log.

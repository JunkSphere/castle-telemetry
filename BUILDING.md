# Building Castle Telemetry

Keep the two projects together. `castle-telemetry-studio/Cargo.toml` sets the program version, Windows file properties and the helper name expected by the native plugin. Update the product entry in `Cargo.lock` with it.

## Windows

Use an x64 developer PowerShell for Visual Studio with the C++ tools and Windows SDK, Rust 1.95 or later, LLVM-MinGW with its 32-bit target, and Python 3.11 or later with `pefile` and `zstandard`. Adjust the LLVM-MinGW path below. Run from the repository root.

```powershell
python -m pip install pefile zstandard
cargo test --locked --manifest-path castle-telemetry-studio/Cargo.toml --no-default-features --lib
cargo build --release --locked --bins --manifest-path castle-telemetry-studio/Cargo.toml
& .\castle-telemetry\build.ps1 -LlvmMingw 'C:\Tools\llvm-mingw'
python build-dependencies/package_release.py --rust-build-dir castle-telemetry-studio/target/release --without-packs
```

The default build directory assumes `CARGO_TARGET_DIR` is unset. Supply the real release directory if you override it. The packager verifies architecture, version, titles and the embedded helper filename before writing a release. The `--without-packs` build is for local testing. Windows Setup needs the full ZIP and index described below. Studio embeds [the default INI](castle-telemetry/castle-telemetry.ini) at compile time. Setup uses the same file when installing the recorder. Keep both project folders together. Configure capture in **File → Recording settings (INI)**.

## Linux to Windows cross-build

The release build uses the LLVM-MinGW toolchain for both targets. With the toolchain installed at the path in `LLVM_MINGW`, run the following from the repository root.

```bash
export LLVM_MINGW="$HOME/llvm-mingw"
export PATH="$LLVM_MINGW/bin:$PATH"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER=x86_64-w64-mingw32-clang
export CC_x86_64_pc_windows_gnullvm=x86_64-w64-mingw32-clang
export AR_x86_64_pc_windows_gnullvm=x86_64-w64-mingw32-ar
rustup target add x86_64-pc-windows-gnullvm
cargo test --manifest-path castle-telemetry-studio/Cargo.toml --locked --no-default-features --lib
cargo build --manifest-path castle-telemetry-studio/Cargo.toml --release --target x86_64-pc-windows-gnullvm --locked --bins
bash castle-telemetry/build.sh
python3 build-dependencies/package_release.py --without-packs
```

### Test coverage

The core tests use synthetic fixtures. The seven synthetic logs are generated locally. From the repository root on Linux, run the commands below before the complete test suite. The host CLI and a C++17 compiler generate the inputs without any game files. On Windows, use the native Studio EXE as the positional argument and add `--cxx cl` from a Visual Studio developer shell.

```bash
cargo build --locked --manifest-path castle-telemetry-studio/Cargo.toml --no-default-features --bin castle-telemetry-studio
python3 build-dependencies/make_examples.py castle-telemetry-studio/target/debug/castle-telemetry-studio
cargo test --locked --manifest-path castle-telemetry-studio/Cargo.toml
```

The generated `.cctlog` files are ignored. Move them out of the examples folder before regenerating if their contents have changed.
 A full `cargo test --locked` in that project includes the GUI tests and needs GUI build dependencies. Some tests are marked ignored because they need local files. Never commit a real campaign, a game install or a private access token.

For the optional reference checks, put the four packs in `resource_packs` next to the test executable. Set `CT_BASELINES` to a folder containing `game/data`, `mods/crusades` and `mods/bossr` with the matching data trees. The campaign test also uses `report/source-check.csv`. The `published_mods` test expects `CT_PACK_DATA` to point at a folder with `crusades.json` and `bossr.json`. Each file maps lowercase relative PAK and audio paths, using forward slashes, to their SHA-256 digests. See [validation](castle-telemetry-studio/VALIDATION.md) for in-game tests.

## Studio and Setup translations

Studio’s [tab-separated catalogue](castle-telemetry-studio/src/gui/i18n.tsv) uses one row per original UI string. Keep columns in the order `en-GB`, `en-US`, `es`, `pt`, `fr`, `de`, `ru`, `zh-CN`, `it`, `ja`, `ko`, `zh-TW`, `pt-BR`, `es-419`. The first column is the exact British English key. An empty translation falls back to that key. Keep code, widget IDs, filenames, player names and recorded fields outside the lookup.

Run `python build-dependencies/localize_studio.py` after adding keys for static widget text. Review its diff and use `i18n::tr` explicitly for captions chosen at runtime. Run `python build-dependencies/localize_studio.py --check` to check for duplicate keys, incorrect column counts and remaining recognised static captions. The normal GUI test suite includes the localisation tests. Studio bundles CJK subsets for the catalogue. To regenerate them after adding characters, use FontTools 4.61.1 with Noto Sans CJK 2.004 and run `python build-dependencies/subset_studio_fonts.py`. Repeat with `--check` and test the language picker on Windows without additional language packs.

Setup uses [installer/messages.isi](installer/messages.isi) for custom messages and Inno Setup language files for standard wizard pages. Keep the language codes in [setup.iss](installer/setup.iss), Studio’s setup command and its language picker in sync.

## Building the playback packs locally

Use Python 3.11 or newer with `zstandard==0.25.0`. Use a clean Vanilla data folder or ZIP and the supported Vanilla executable. The builder verifies the executable and reads its English text table once for all mods. It never runs the executable. Mods that change the executable are outside the supported scope.

```sh
python build-dependencies/build_playback.py --vanilla data.zip --exe castle.exe --mod refracted Refracted 1.2.4 refracted.zip --out resource_packs
```

Repeat `--mod KEY NAME VERSION SOURCE` for more mods. Each mod reuses identical Vanilla pages. The resulting files contain game resources. Keep them local and out of the source repository.

## Prepare a release

The packager checks the supplied cc-plugins loader against its pinned SHA-256. The ZIP includes the loader and instructions under `cc-plugins`. The archive digest covers both files. Setup can install `dinput8.dll` beside `castle.exe` only when missing. Keep the versioned Studio, recorder and helper names in the ZIP and its index. From 0.9.4, Setup maps those entries to `castle-telemetry-studio.exe` in the application folder, `plugins\castle-telemetry.dll` and `CastleTelemetry\castle-telemetry-art.exe` in the game folder. The ZIP keeps both game components under `plugins`.

To reuse existing packs locally, run `python3 build-dependencies/restore_packs.py path/to/castle-telemetry-windows.zip` from the repository root. This requires an empty destination path. It checks each SHA-256 against `packs.json`. The Windows release workflow performs this step automatically.

For a release with packs, put the exact `.cctpack` files listed in [packs.json](build-dependencies/packs.json) in an untracked `resource_packs` directory at the repository root. You can also pass `--resource-packs PATH`. Run the packaging command above with `--without-packs` removed. On Linux the optional `--max-compression` switch uses the system libdeflate shared library to write a smaller, standard Deflate ZIP.

The standard command writes `castle-telemetry-windows.zip`, `castle-telemetry-update.json` and a community source backup under `releases/<version>`. Only the full build produces an update index. Keep its local name for ZIP tests. For 0.9 and later publish that same file only as `castle-telemetry-installed.json`, which Studio 0.9.4 and later uses for in-app updates. Run `--essentials-only` to omit the source backup. For an independent archive test, set `CT_RELEASE_DIR` to the absolute path of that release directory and run the following from the repository root.

```powershell
cargo test --manifest-path castle-telemetry-studio/Cargo.toml --locked --lib --no-default-features -- --ignored release_zip_ranges --nocapture
```

To test an upgrade of a mock plugin pair and restore a missing Troll Mod pack, also set `CT_PACK_DIR` to the absolute path of the matching `resource_packs` folder and replace `release_zip_ranges` with `release_repair_and_install_existing_pair`. Both tests work on temporary files.

## Build Windows Setup for 0.9 and later

On Windows, install Inno Setup 6 with its language files and make `ISCC.exe` available on `PATH` or in the standard installation directory. Use Python 3.11 or later. For a cross-build, copy the full ZIP and matching index to the Windows machine and check out the same source revision. From the repository root, run the command with the version from Cargo.

```powershell
python build-dependencies/build_installer.py 1.0.1 releases/1.0.1
```

The script accepts the local `castle-telemetry-update.json` or the release name `castle-telemetry-installed.json`. It checks the archive, entries, pack pins and loader digest, downloads the pinned additional language files and compiles [installer/setup.iss](installer/setup.iss). It writes `castle-telemetry-setup.exe` and `SETUP_SHA256` in the given folder. Move any previous installer elsewhere before rebuilding. The executable must fit in a single file smaller than 2 GiB.

Local builds use [the reviewed list of older binaries](installer/legacy-plugins.txt). The release workflow adds later published recorder and helper hashes from the matching GitHub release indexes. It runs `--smoke-test` on a disposable GitHub-hosted Windows runner. The test starts with a mock game folder containing only `castle.exe`. It checks loader installation and opt-out, adding recording after a viewer-only install, repair, uninstall and preservation of shared and user-owned files. The development branch runs these checks with a small test pack. Release checks use the official packs.

For manual tests, use a disposable Windows account. **A fresh installation resets the account’s Studio preferences and the selected recorder INI.** Check playback without a game, a separate installation with the recorder, a custom recording path and a fresh capture. Verify your selected language in Setup and Studio, change it under **Settings → Appearance**, then test repair and removal. Follow [Publishing on GitHub](PUBLISHING.md) for the release asset names and update checks.

## Check logs and Demo storage

On a fresh installation or when adding the recorder, check these Setup choices against the installed INI.

| Setup argument | Preset | `demo` | `compact_timing` | `rng_enabled` | `intra_tick` |
| --- | --- | --- | --- | --- | --- |
| None or `/CTMode=log` | Log | 0 | 0 | 1 | 1 |
| `/CTMode=demo` | Demo | 1 | 0 | 0 | 0 |
| `/CTMode=reduced-demo` | Reduced Demo | 1 | 1 | 0 | 0 |

Check that **Split for sharing** starts at 20 MiB (20,971,520 bytes) per part, including the 128-byte header. Try a fractional MiB limit and verify that updates and repairs preserve its exact byte count and the modified INI. Export a Log to both Demo types, reopen each file and check that only the Reduced Demo declares omitted timestamps. Compare the tick clocks and confirm Studio offers no conversion back to a Log.

Run these checks from the repository root with the Python dependencies above.

```powershell
python build-dependencies/measure_intra_tick.py --multi-page
python build-dependencies/enemy_spawns.py --self-test
$env:CT_PACK_DIR = (Resolve-Path resource_packs).Path
cargo test --locked --manifest-path castle-telemetry-studio/Cargo.toml --no-default-features --lib compact_demo_with_vanilla_packs -- --ignored --nocapture
```

The Python comparison estimates the cost of intermediate writes using the same compression settings on both variants. It also accepts a completed recording containing ordered writes as its argument. It reads the log locally and reports aggregate sizes.

For a byte comparison, the Studio checks and the release workflow feed generated data through the actual C++ writer and decode it in Rust. The checks exercise span prediction, counter columns and drawing data. They compare the restored gameplay and RNG bytes with the original streams, including when reading frames in reverse order. To repeat that test without intermediate writes, add `--no-writes` to the `--emit-demo --multi-page` command. Keep the clock, inputs, actor count and number of display pages the same. Use the gameplay stream alone when reporting sizes, as the fixture adds a second stream of test bytes to check decoder isolation.

The pack test builds a Demo with embedded artwork and a second copy that uses verified pack references. It compares the original compressed recording frames and the full reconstructed artwork signature. Keep the matching resource packs installed when opening a linked copy.

### Selection export and compression benchmarks

Run the benchmark from the repository root. It generates a recording locally and times short and long selections from an already open session. It checks the saved gameplay and RNG data separately from the export timings.

```powershell
cargo test --release --locked --manifest-path castle-telemetry-studio/Cargo.toml --no-default-features --test selection_perf -- --include-ignored --nocapture --test-threads=1
```

For a comparison, use the same test file, machine, Rust toolchain and release profile on both revisions. Check output sizes and hashes alongside the median times.

### Playback checks

Run `castle-telemetry-studio audit-render recording.cctlog --output report --context 10 --jobs 1 --ticks 120,121,122,120` with a new output folder. The command also accepts Demos. Omit the tick list to inspect a full recording. Use one reader to check normal and repeated seeks in order. Compare the counts in `ticks-000.tsv` and the selected movie and actor branches in `details-000.tsv` against the source. A nonempty branch alone cannot confirm that a texture is correct.

For a recording without embedded art, put matching official packs beside Studio in `resource_packs`. If the original files are unavailable, review the reported differences first. For example, `--preview-differences main,map` explicitly accepts a visual preview only when those two files differ. Record that limitation alongside the results. Keep personal recordings and generated reports out of source control.

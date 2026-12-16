# Building Castle Telemetry

Keep the two projects together. `castle-telemetry-studio/Cargo.toml` sets the program version, Windows file properties and the helper name expected by the native plugin. Update the product entry in `Cargo.lock` with it.

## Windows

Use an x64 developer PowerShell for Visual Studio with the C++ tools and Windows SDK, Rust 1.95 or later, LLVM-MinGW with its 32-bit target, and Python 3.11 or later with `pefile`. Adjust the LLVM-MinGW path below. Run from the repository root.

```powershell
python -m pip install pefile
cargo test --locked --manifest-path castle-telemetry-studio/Cargo.toml --no-default-features --lib
cargo build --release --locked --bins --manifest-path castle-telemetry-studio/Cargo.toml
& .\castle-telemetry\build.ps1 -LlvmMingw 'C:\Tools\llvm-mingw'
python build-dependencies/package_release.py --rust-build-dir castle-telemetry-studio/target/release --without-packs
```

The default build directory assumes `CARGO_TARGET_DIR` is unset. Supply the real release directory if you override it. The packager verifies architecture, version, titles and the embedded helper filename before writing a release. The user ZIP works without a custom INI. Studio embeds [the default INI](castle-telemetry/castle-telemetry.ini) at compile time. Keep both project folders together. Configure capture in **File → Recording settings (INI)**.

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

The core tests use synthetic fixtures. The seven demonstration logs are generated locally. From the repository root on Linux, run the commands below before the complete test suite. The host CLI and a C++17 compiler generate the inputs without any game files. On Windows, use the native Studio EXE as the positional argument and add `--cxx cl` from a Visual Studio developer shell.

```bash
cargo build --locked --manifest-path castle-telemetry-studio/Cargo.toml --no-default-features --bin castle-telemetry-studio
python3 build-dependencies/make_examples.py castle-telemetry-studio/target/debug/castle-telemetry-studio
cargo test --locked --manifest-path castle-telemetry-studio/Cargo.toml
```

The generated `.cctlog` files are ignored. Move them out of the examples folder before regenerating if their contents have changed.
 A full `cargo test --locked` in that project includes the GUI tests and needs GUI build dependencies. Some tests are marked ignored because they need local files. Never commit a real campaign, a game install or a private access token.

For the optional reference checks, put the four packs in `resource_packs` next to the test executable. Set `CT_BASELINES` to a folder containing `game/data`, `mods/crusades` and `mods/bossr` with the matching data trees. The campaign test also uses `report/source-check.csv`. The `published_mods` test expects `CT_PACK_DATA` to point at a folder with `crusades.json` and `bossr.json`. Each file maps lowercase relative PAK and audio paths, using forward slashes, to their SHA-256 digests. See [validation](castle-telemetry-studio/VALIDATION.md) for in-game tests.

## Prepare a release

The packager checks the supplied cc-plugins loader against its pinned SHA-256. The ZIP includes it and the instructions under `cc-plugins` for manual installation. These two files are covered by the archive digest. The updater never writes either file to the game directory.

To reuse existing packs locally, run `python3 build-dependencies/restore_packs.py path/to/castle-telemetry-windows.zip` from the repository root. This requires an empty destination path. It checks each SHA-256 against `packs.json`. The Windows release workflow performs this step automatically.

For a release with packs, put the exact `.cctpack` files listed in [packs.json](build-dependencies/packs.json) in an untracked `resource_packs` directory at the repository root. You can also pass `--resource-packs PATH`. Run the packaging command above with `--without-packs` removed. On Linux the optional `--max-compression` switch uses the system libdeflate shared library to write a smaller, standard Deflate ZIP.

The standard command writes `castle-telemetry-windows.zip`, `castle-telemetry-update.json` and a community source backup under `releases/<version>`. Only the full build produces an update index. Run `--essentials-only` to omit the source backup. For an independent archive test, set `CT_RELEASE_DIR` to the absolute path of that release directory and run the following from the repository root.

```powershell
cargo test --manifest-path castle-telemetry-studio/Cargo.toml --locked --lib --no-default-features -- --ignored release_zip_ranges --nocapture
```

To test an upgrade of a mock plugin pair and restore a missing Troll Mod pack, also set `CT_PACK_DIR` to the absolute path of the matching `resource_packs` folder and replace `release_zip_ranges` with `release_repair_and_install_existing_pair`. Both tests work on temporary files.

Test the Windows archive in a clean folder. Check all pack names under **Resource packs**, open a sample and verify a fresh capture with the matching plugin and helper. Follow [Publishing on GitHub](PUBLISHING.md) to distribute the two assets and maintain the automatic update feed.

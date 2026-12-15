# Castle Telemetry

**[Download Castle Telemetry for Windows](https://github.com/JunkSphere/castle-telemetry/releases/latest/download/castle-telemetry-windows.zip)** · [All releases](https://github.com/JunkSphere/castle-telemetry/releases) · [0.7.1 release notes](RELEASE_NOTES.md) · [User guide](START_HERE.md) · [Build from source](BUILDING.md)

Castle Telemetry records Castle Crashers challenge runs for offline review. Step through a fight one tick at a time, follow a particular enemy or slot, and check what the game recorded about movement, inputs, damage and RNG.

The Windows ZIP contains Studio, the recorder, the artwork helper and four resource packs. The green **Code** menu downloads the project source. Players only need the Windows ZIP. The small `castle-telemetry-update.json` asset is for Studio’s updater.

## Start recording

1. Close Castle Crashers. Extract the whole Windows ZIP into a new folder outside the game. Keep `resource_packs` beside Studio.
2. With a working **cc-plugins** installation, move any previous Castle Telemetry DLL and artwork helper out of the game's `plugins` folder. Copy **both files** from the new `plugins` folder into it. Keep your loader, other plugins and personal INI.
3. Launch the game as usual. Play a short level and exit normally. Leave the current mod installed until the artwork helper finishes. Studio can stay closed.
4. Open `castle-telemetry-studio-v0.7.1.exe`, choose **Open recording** and select the `-art.cctlog` under `CastleCrashers\telemetry-logs\ready`.

The usual Steam plugin folder is `C:\Program Files (x86)\Steam\steamapps\common\CastleCrashers\plugins`. You only need Studio and its packs to inspect an existing artwork recording.

## Updating

For the first upgrade from an older version, extract 0.7.1 to a fresh folder. In Studio, choose **Check for updates**. You can enable **Check at startup and ask before updating** and choose the game’s existing `plugins` folder. Both settings are optional. Studio shows the file changes before you approve a download.

The updater checks GitHub’s latest public release. It can update Studio, its bundled DLL and helper, official resource packs and the selected game plugin pair. Close the game and wait for the helper to finish first. Changed files have backups in `telemetry-update-backups`. Keep your current settings, loader, game data and recordings. See [how updates work](START_HERE.md#optional-windows-updates).

## Review a run

- **Positions** shows the recorded scene and actors. Space plays or pauses. Tap Left or Right to step one tick, or hold to move continuously. Click an actor to inspect it.
- **Inputs** distinguishes a positive in-game check from a button held without a recorded check. A positive check does not guarantee that the game carried out an action.
- **Analysis** supports ranges, graphs, custom calculations, equipment comparisons and RNG coherence checks. Review the selected mod before interpreting an analysis.
- **Sounds** uses the installed packs for playback. Start with **Sound playback** enabled if you want to hear recorded requests.

## Resource packs in 0.7.1

| Pack | Contents |
| --- | --- |
| Vanilla 3.3 | Base art, sound effects, music and reference data |
| Troll Mod 5.1.2 | Additional artwork. This pack has no separate audio bank or level fingerprint profile. |
| Crusades 2.1 | Additional artwork, audio and reference data |
| BossR 2.0 | Additional artwork, audio and reference data. Its conditional weapon assignments do not provide a complete reference table. |

Packs supply reusable assets. Each run still records its own placements, frames and game events. **Resource packs → Save smaller copy** can link matching resources to installed packs. Keep the full original. Recipients need the same packs for a linked copy.

### Missing artwork or a crash

Keep the original `.cctlog` under `CastleCrashers\telemetry-logs`. If the capture was interrupted, use **File → Recover log** to make a separate copy. For a complete or recovered log, choose **File → Auto artwork** and select the matching `CastleCrashers\data` folder. Use the same mod files that were active during the session. A recording cannot recover an event that was never written.

### Privacy and scope

Recording and review are local. Logs can contain player names, on-screen text and script data. Check a recording before sharing it. Analysis describes captured observations and available reference data. It cannot certify a run on its own.

## Development

The [native recorder](castle-telemetry/) is a 32-bit Windows plugin. [Studio and the artwork helper](castle-telemetry-studio/) are 64-bit Rust applications. See [Building](BUILDING.md) for testing and packaging, and [Publishing](PUBLISHING.md) for the GitHub release checklist. The source tree contains generators for seven synthetic demonstrations. No recordings are checked into the repository. Keep game data, personal captures and compiled packs outside Git.

Original project code is under the [MIT license](LICENSE). See [third-party notices](castle-telemetry-studio/THIRD_PARTY.md) and the native dependency licenses under [third_party](castle-telemetry/third_party/). Game and mod assets have their own terms.

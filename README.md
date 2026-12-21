# Castle Telemetry

Record a Castle Crashers session and replay it one tick at a time. Pause a fight in Studio to compare an attack’s hitbox with the target’s position and health. Follow characters beyond the camera’s edge, graph their movement or save a single encounter to share.

**[Download 0.9.9 for Windows](https://github.com/JunkSphere/castle-telemetry/releases/latest/download/castle-telemetry-setup.exe)** · [Installation and controls](START_HERE.md) · [Feature guide](FEATURES.md) · [All releases](https://github.com/JunkSphere/castle-telemetry/releases)

## Get started

Run `castle-telemetry-setup.exe` with Castle Crashers closed. The installer includes Studio and the official [resource packs](FEATURES.md#artwork-and-resource-packs).

- **Watch a recording.** Choose **Studio only**. You don’t need the game installed. Open a Log (`.cctlog`) or Demo (`.cctdemo`) in Studio. For a split recording, put all the parts in one folder and open any `.cctpart`.
- **Record a run.** Choose **Studio and game recorder**, select the folder containing `castle.exe` and leave **Log** selected. Play as usual, then exit the game and choose **Open recording…** in Studio. Studio can stay closed while you play.

Already installed? Follow the [Windows update instructions](START_HERE.md#windows-updates) to keep your settings. [Linux and macOS previews](https://github.com/JunkSphere/castle-telemetry/blob/main/docs/desktop-preview.md) can open existing recordings. Recording requires Windows.

## Features

Studio reconstructs gameplay from recorded states and events. Jump to any recorded tick to inspect the inputs, positions and damage captured at that moment.

| Task | Try this in Studio |
| --- | --- |
| [Review a fight](FEATURES.md#playback-and-camera) | Choose **Scene visit**, pause with **Space** and step with **Left** or **Right**. |
| [Check a hit](FEATURES.md#check-a-hit) | Press **H** for attack hitboxes. Check the target’s HP before and after the attack. |
| [Follow one character](FEATURES.md#actors-and-attributes) | In **Display → Guides → Entity labels**, choose **Enable all**. Select a label in **Positions** to open **Inspect**. |
| [Compare damage](FEATURES.md#analysis-and-diagnostics) | Open **Analysis** and switch between the whole recording, the current scene and a tick range. |
| [Inspect recorded scripts](FEATURES.md#main-and-level-scripts) | Open **Session → SWF code** to see which MAIN and level scripts the Log contains. |

[Follow the illustrated tutorial](castle-telemetry-studio/docs/first-clip.md) to find an actor outside the camera view and save a clip.

## Sharing recordings

Press **Ctrl+E** to [export a selection](START_HERE.md#export-a-clip-or-smaller-copy). Choose **Save selection…** to keep the recorded detail for that range. For a smaller playback file, export a Demo and keep the original Log for analysis.

**Save with maximum compression…** preserves the recorded data. If the file is still too large, [split it into parts](START_HERE.md#split-a-recording). The default limit is **20 MiB** per part.

Recordings stay on your computer until you share them. Check names, private text and mod permissions first. Even a short clip can contain complete scripts.

## Versions

- [0.9.9 for Windows](https://github.com/JunkSphere/castle-telemetry/releases/tag/v0.9.9) is the current release. It adds **Save with maximum compression…** for Logs and selections.
- [1.0.0 is in development](CHANGELOG.md#100-unreleased). The preview remembers your mod choice for matching Logs and can save just the differences between recorded scripts and the matching playback pack. **Overjuggle** replaces **Damage at 0 HP** with the same calculation.

## Development

The [recorder](castle-telemetry/) is a 32-bit Windows plugin. [Studio and the artwork helper](castle-telemetry-studio/) are 64-bit Rust applications. See [Building and testing](BUILDING.md), [building playback packs](BUILDING.md#building-the-playback-packs-locally) and [publishing a release](PUBLISHING.md). Keep game data, personal recordings and compiled packs out of Git.

Original project code uses the [MIT licence](LICENSE). See [Studio’s third-party notices](castle-telemetry-studio/THIRD_PARTY.md) and [native dependencies](castle-telemetry/third_party/). Game and mod assets have their own terms.

# Castle Telemetry

Record a Castle Crashers session and replay it one tick at a time. Pause a fight in Studio to compare an attack’s hitbox with the target’s position and health. Follow characters beyond the camera’s edge, graph their movement or save a single encounter to share.

**[Download 1.1.0 for Windows](https://github.com/JunkSphere/castle-telemetry/releases/latest/download/castle-telemetry-setup.exe)** · [Installation and controls](START_HERE.md) · [Feature guide](FEATURES.md) · [All releases](https://github.com/JunkSphere/castle-telemetry/releases)

<p align="center">
  <a href="docs/screenshots/game-behaviour.webp"><img src="docs/screenshots/game-behaviour.webp" alt="Studio showing player health and an attack hitbox" width="32%"></a>
  <a href="docs/screenshots/boss-attack.webp"><img src="docs/screenshots/boss-attack.webp" alt="Studio showing a boss attack with the targeting and HUD panels open" width="32%"></a>
  <a href="docs/screenshots/enemy-priorities.webp"><img src="docs/screenshots/enemy-priorities.webp" alt="Studio showing enemy health, targeting priorities and camera bounds" width="32%"></a>
</p>

**Experimental downloads** · [Linux x86-64 viewer 1.1.0](https://github.com/JunkSphere/castle-telemetry/releases/download/v1.1.0-desktop.1/castle-telemetry-studio-v1.1.0-linux-x86_64.tar.gz) · [macOS Intel bundle 1.0.2](https://github.com/JunkSphere/castle-telemetry/releases/download/v1.0.2-desktop.2/castle-telemetry-v1.0.2-macos-x86_64.zip) · [Manual setup and older bundles](docs/desktop-preview.md)

**[Install or update Studio on Linux](docs/desktop-preview.md#linux-x86-64)** · Run this command on x86-64 Linux to get the latest published native Studio build and the latest official resource packs. Run it again to update both. Watching recordings requires no game, Wine or Proton.

```sh
curl -fsSL https://raw.githubusercontent.com/JunkSphere/castle-telemetry/main/install-linux.py | python3 -
```

## Get started on Windows

Run `castle-telemetry-setup.exe` with Castle Crashers closed. The installer includes Studio and the official [resource packs](FEATURES.md#artwork-and-resource-packs).

- **Watch a recording.** Choose **Studio only**. You don’t need the game installed. Open a Log (`.cctlog`) or Demo (`.cctdemo`) in Studio. For a split recording, put all the parts in one folder and open any `.cctpart`.
- **Record a run.** Choose **Studio and game recorder**, select the folder containing `castle.exe` and leave **Log** selected. Play as usual, then exit the game and choose **Manage recordings…** in Studio. Studio can stay closed while you play.

Already installed? Follow the [Windows update instructions](START_HERE.md#windows-updates) to keep your settings.

## Features

Studio reconstructs gameplay from recorded states and events. Jump to any recorded tick to inspect the inputs, positions and damage captured at that moment.

| Task | Try this in Studio |
| --- | --- |
| [Review a fight](FEATURES.md#playback-and-camera) | Choose **Scene visit**, pause with **Space** and step with **Left** or **Right**. |
| [Check a hit](FEATURES.md#check-a-hit) | Press **H** for attack hitboxes. Check the target’s HP before and after the attack. |
| [Follow one character](FEATURES.md#actors-and-attributes) | In **Display → Guides → Entity labels**, choose **Enable all**. Select a label in **Positions** to open **Inspect**. |
| [Compare damage](FEATURES.md#analysis-and-diagnostics) | Open **Analysis** and switch between the whole recording, the current scene and a tick range. |
| [Inspect recorded scripts](FEATURES.md#main-and-level-scripts) | Open **Session → SWF code** to see which MAIN and level scripts the Log contains. |

## Sharing recordings

In **Manage recordings…** (**Ctrl+O**), select a Log, Demo or any part of a complete split set. Choose **Export…** for whole-file options such as compression, Demo conversion and original streams. Studio shows the options available for that recording. **Split for sharing…** and **Extract for playback…** are also available directly. Your current tab and playback position stay the same.

To [export a clip](START_HERE.md#export-a-clip-or-smaller-copy), tick **Export selection** and enter the context and both tick numbers. If the recording is already open, press **Ctrl+E** to choose the range on the timeline. Choose **Save selection…** to keep the recorded detail for that range. For a smaller playback file, export a Demo and keep the original Log for analysis.

**Save with maximum compression…** preserves the recorded data. If the file is still too large, [split it into parts](START_HERE.md#split-a-recording). The default limit is **20 MiB** per part.

Recordings stay on your computer until you share them. Check names, private text and mod permissions first. Even a short clip can contain complete scripts.

## What’s new in 1.1.0

A global script can receive an actor from another loaded movie. The recorder now checks that argument against the active actor in the current game. In [RNG → Calls](FEATURES.md#random-call-sites), look for a slot and actor UID beside the receiver. If verification fails, the row shows where the check stopped.

Leave **Update game plugins** ticked when updating. Choose **Log**, then enable **Random number generation (RNG)** and **Record random(n) call sites** under **File → Recording settings (INI)… → Standard rules → Gameplay**. Save the INI and restart the game. Older recordings cannot recover missing arguments.

[Windows release](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.1.0) · [Experimental Linux release](https://github.com/JunkSphere/castle-telemetry/releases/tag/v1.1.0-desktop.1) · [Full changelog](CHANGELOG.md#110)

## Development

The [recorder](castle-telemetry/) is a 32-bit Windows plugin. [Studio and the artwork helper](castle-telemetry-studio/) are 64-bit Rust applications. See [Building and testing](BUILDING.md), [building playback packs](BUILDING.md#building-the-playback-packs-locally) and [publishing a release](PUBLISHING.md). Keep game data, personal recordings and compiled packs out of Git.

Original project code uses the [MIT licence](LICENSE). See [Studio’s third-party notices](castle-telemetry-studio/THIRD_PARTY.md) and [native dependencies](castle-telemetry/third_party/). Game and mod assets have their own terms.

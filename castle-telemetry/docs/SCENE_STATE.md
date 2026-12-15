# Scene asset names — rng-state-1

The primary scene label is now the asset basename, as requested: `map`, `mapsoulfly`, `soulflylevel68`, `level11`, and so on. It is read from `main.s_levelpath` and stripped of its directory and extension. For example, `../mapsoulfly/mapsoulfly.swf` produces `scene:"mapsoulfly"`. This identifies the script's scene asset; the DLL does not independently read or infer the on-disk PAK filename.

Each `tick_end` and `scene_state` includes `scene`, `scene_status` and `scene_id`. During `scene_status:"loading"`, the name is the **destination** being requested. `loaded` requires a readable complete path, ready loader and resolved non-loading main function; it does not mean combat or player input is active. Missing/unreadable evidence gives `unknown`; unavailable or overlong names give `scene:null`. Names are limited to 63 bytes, and the retained path to 79 bytes. Truncated paths never supply a name.

Scene changes retain their typed evidence, joined by `(session, context, scene_id)`. IDs increase within each VM context generation; zero means no associated evidence record. These values describe the snapshot after that context's native update, not the exact instant of every nested function call. The older `location` classification remains for compatibility, but consumers should display the scene name and separate status.

## The previous unknown-label bug

The user's scene-state-1 capture had readable paths but all 2,198 snapshots were classified unknown. The live `main.fp_Main` and `f_LoadNewLevel` references use tag `0x4000`; the earlier code accepted only the interpreter-definition tag `0x200`. It therefore discarded valid references before comparing them.

Independent native evidence at RVA `0x11dff8` (preferred VA `0x51dff8`) is:

```text
c7 46 18 00 40 00 00   mov dword ptr [esi+0x18], 0x4000
```

This initializes the callable-reference object's type. The current code accepts readable non-null references with either verified tag, `0x200` or `0x4000`. The seven bytes are now part of the guarded executable profile. The subsequent rng-state-1 live capture confirms scene names and loading/loaded transitions, with only three initial unknown snapshots; see RNG_LIVE_CAPTURE.md.

## Evidence from scripts and the latest capture

The supplied MAIN's decompiled `scripts/frame_2/DoAction.as` establishes:

- Lines 1–5: `f_SetMainfp` resets the state counter and assigns `main.fp_Main`.
- Lines 7–19: `f_ChangeLevel` stores the destination in `main.s_levelpath`, optionally redirects the map to `map_new`, then selects `f_LoadNewLevel`.
- Lines 54–75: loading cleans up, clears `loader.b_loaded`, unloads, and calls `loadMovie(main.s_levelpath, loader)`.
- Lines 77–94: the loader waits for `b_loaded` before selecting the asset's `f_Init` function.
- Lines 219–222: initial paths include editor initialization and lobby.

The main clip's load script initializes an empty path and `fp_Main=f_Null`; its enter-frame handler invokes `fp_Main(this)`. The destination path can change while the old world remains loaded, so loading-function comparison takes priority over path/world presence. Modified scripts must preserve that transition contract for `scene_status` to retain this meaning.

The second live capture contains the following complete paths. The user confirmed both `map` and `mapsoulfly` are world maps in this mod.

| Observed script path | New scene name |
| --- | --- |
| `../lobby/lobby.swf` | `lobby` |
| `../map/map.swf` | `map` |
| `../mapsoulfly/mapsoulfly.swf` | `mapsoulfly` |
| `../soulflylevelbonus1/soulflylevelbonus1.swf` | `soulflylevelbonus1` |
| `../soulflylevel68/soulflylevel68.swf` | `soulflylevel68` |
| `../level11/level11.swf` | `level11` |

These are observed paths, not newly verified live output from rng-state-1. No special-case knowledge of a level name is required to extract its basename.

## Retained secondary classification

| Location | Evidence required |
| --- | --- |
| `loading` | Resolved current function equals `f_LoadNewLevel`, or readable loader `b_loaded` is false |
| `map` | Ready loader and resolved non-loading function; complete path ends in `map/map.swf`, `map_new/map_new.swf` or `mapsoulfly/mapsoulfly.swf` |
| `level` | Same readiness checks; non-map/non-menu path and configured gameplay world exists |
| `other` | Same readiness checks with `lobby/lobby.swf` or `pbp_editorinit/pbp_editorinit.swf` |
| `unknown` | Missing/truncated/unresolved evidence, indexing, or unrecognized scene without the gameplay world |

Suffix matching is case-insensitive with slash normalization and complete component boundaries. An arbitrary custom map may not receive the map classification; its name is still recorded directly. Pauses, cutscenes and death are not separate statuses. `_root.level`, health and enemy count do not determine the scene name.

## Recorded evidence and test

`scene_state` retains typed `level_path`, `_root.level` as `level_id`, `loader_loaded`, `main_function`, resolved `loading_function`, `world_value` with allocation cookie, and `main_state`. Function lookup uses the already verified MovieClip table at `+0x134` and, if needed, the shared Scene at VM `+0x5c`. `loading_function_source` identifies root/shared_scene/unresolved. `main_state` alone does not cause another state event.

Full evidence is emitted on changes; snapshots carry the current name/status/reference. Copies use the existing buffered queue, and scene inspection is included in `snapshot_qpc`. `f_ChangeLevel` is automatically selected for entry/return tracing within the call budget, even with an older INI.

For the next test, visit both mod maps, enter a level and return. Compare the names against the actual scenes and check loading/loaded transitions. Quit the game normally, then send the matching JSONL and RNG files. auto-stop-1 writes the final records automatically on the supported exit path; STOP files are ignored. Scene-name observation itself adds no native hook; RNG adds three and automatic shutdown adds one.

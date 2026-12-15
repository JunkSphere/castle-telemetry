# Logical camera capture in compact-1

This adds direct, read-only property observations to the existing end-of-tick snapshot. It introduces no hook addresses, native layouts, property getters, script edits or PAK changes. Property names are resolved through the already validated native name table and safe property reader. The queued Event already has room for 16 captured values; the callback's record layout is unchanged.

## Script evidence

The supplied decrypted/decompiled MAIN, `scripts/frame_2/DoAction.as`, supplies these anchors:

- Constants around lines 185–207 define GAME_WIDTH/GAME_HEIGHT/HALF_GAME_WIDTH and screen/scale values. These values are read from the runtime, not hardcoded.
- `f_InitCamera(zone)` around line 1066 initializes logical bounds and camera fields on its camera-state object.
- `f_UpdateCamera(zone)` around line 1462 calls `f_UpdateScrollZoom` and updates rotation/shake.
- `f_UpdateScrollZoom(zone)` around line 1588 sets `scale_mod = 100 / scale`, computes the compensated camera Y, and sets the logical viewport edges around lines 1731 onward. Its unclamped equations are:
  - compensated Y = camera_y − 100
  - top = −(compensated Y + GAME_HEIGHT × scale_mod)
  - bottom = −compensated Y
  - left = −(camera_x + HALF_GAME_WIDTH × scale_mod)
  - right = −(camera_x − HALF_GAME_WIDTH × scale_mod)
- Later code clamps/recomputes those bounds and assigns position/scale/rotation to the displayed loader hierarchy around lines 1790–1826. `ride_rotation` can override rotation.
- Other routines explicitly use `_root.main.left/right/top/bottom/camera_x/scale_mod` for visibility/culling around lines 1288–1332 and 2115–2160. This supports `_root.main` as the camera-state object; the writer records the observed values and reports missing fields if a mod differs.

The implementation copies nine fields from root.main and seven root fields; see COMPACT_FORMAT.md for the exact list and flags. It validates the logical rectangle independently of optional fields. Existing names/indexing budgets remain in force, and camera work counts toward the existing snapshot time budget.

## Confirmed versus unverified

Confirmed statically: property names, camera equations, visibility references, and display-transform assignments in the supplied scripts. Confirmed in host tests: missing/non-numeric/non-finite/reversed bounds do not become valid rectangles; typed values use the existing encoding; the GUI pans/re-centres correctly using synthetic bounds.

**Not yet confirmed in live compact-1 gameplay:** these particular properties resolving and following the camera in the user's current mod. The older capture contains no camera events. There is no claim of pixel-exact reconstruction, rotation/shake/interpolation matching, or measured in-game overhead for this addition.

## First live check

Replace the telemetry plugin while the game is closed. Enter a level, walk until the camera scrolls, move near a level edge, and let enemies remain just outside the visible area. Return to the world map, then quit normally. Open the resulting single `.cctlog` in Studio.

In Entities, inspect `camera_state`: confirm `frame_valid: true`, changing camera/bounds values, and plausible GAME_WIDTH/GAME_HEIGHT/scale_mod. In Positions, check that the dotted rectangle follows the screen's logical ground area and that enemies outside it remain represented. Drag away, then press Centre on camera. Compare level edges with video. If the frame remains invalid, retain the record's flags, scene status and typed property statuses for diagnosis; do not substitute guessed offsets.

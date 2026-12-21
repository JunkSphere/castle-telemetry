# Body height and animation playback in Studio 0.6.9

## Get a moving recording

1. Install the telemetry DLL and artwork helper in the existing game `plugins` folder. Keep the loader, ping fix and INI. Extract Studio outside the game.
2. Start the game, play a level and quit normally. Leave the active PAKs installed until the artwork report appears.
3. Open the `-art.cctlog` copy from `CastleCrashers\telemetry-logs\with-artwork` in Studio 0.6.9. The original capture preserves raw telemetry. Recipients of the artwork copy need no game files.
4. In **Display**, turn on **Character sprites**, **Character animations**, **Apply body height** and **Height guides**. These default to on. **Height numbers** defaults to off and controls numeric labels independently. Select a character to see its pose in **Inspect**. **Facing and frames** controls the counter text. Switching animations off returns to standing art. The other display controls still work independently.
5. **Space** toggles playback. Tap **←** or **→** to step a simulation tick. Hold either arrow for continuous reverse or forward review. Scrubbing and stepping resolve a pose from the new tick each time. They do not play an independent loop.

For an existing capture with counters, choose **Auto artwork…**, select the matching active `data` folder and save a new file. Rebuilding from the original gives the new scene resolution. If all you have is a static or animated copy, Studio retains its backgrounds and geometry and checks that the replacement preserves every existing animation key before saving. A recording without playheads cannot supply exact poses.

## Direction, accessories and moving parts

The supplied MAIN uses `f_Flag` and `f_Wings` to stop a clip on a specific frame. In the supplied player movie the first flag frame is empty and frames 2 through 6 are visible. The player setup in MAIN sets `flag` to 1 outside game mode 3. Older artwork advanced the flag with the character's movement. Rebuilt artwork keeps the selected frame and hides a missing selector. Genuine flags can still appear. The new graphics branch also checks `prime` on certain clips in player frame 3. That override has no independent measurement here.

The helper accounts for horizontal reflection already present in a body placement before applying actor facing. This covers the scorpion and the Barbarian Boss punch. Nested timelines that start with a literal Stop stay on the first pose until an explicit selection is available. This hides extra images in the held boomerang animation. A real trail consists of separately spawned effects.

For a compatible enemy, the helper separates named body children into layers in their original drawing order. Studio applies captured local positions and frames, including those of new enemies using the same structure. If a layer is unavailable Studio uses the full pose. For older recordings of the matching nine-frame antlion body, `f_Antlion` supplies the rules. The head uses the facing-adjusted `head_x` and `head_y - 60`. The torso uses half that horizontal movement and `head_y / 2 - 45`. Masks, deeper attachments, arbitrary scripts and changes to part rotation or scale can still differ.

## Buried player and magic

The player action `burried` has a separate joystick clip. The moving prompt uses its measured playhead when present.

The FX scan supports splash effects, tornado layers, magic auras, jumps and dust. For compatible tornadoes an inner spinning layer keeps playing when the outer clip stops. The helper stores the needed frames locally. Colour, placement and timing can differ for unobserved script changes. Turning off **Apply body height** leaves projectile and effect positions intact.

## Short body clips and the shield effect

The `walkthru` body contains a moving child. Its recorded child frame selects the pose. Rebuilding artwork cannot reveal an unrecorded playhead.

The vanilla `blocking` clip contains a separate `laser` timeline. Its first frame is blank and executes a literal Stop. Level 35 can explicitly trigger the shield flash. Walking alone now leaves the flash on that blank frame. A new recording can show an observed trigger. An older log lacks that counter and cannot establish when a real flash happened.

## Projectiles

The shot leaves the actor’s bow and appears as an independent FX entity. The helper renders the observed body image at world scale. The map uses the recorded body offset, facing and explicit rotation. A green arrow or dot represents an unresolved shot. No positions are extrapolated. A shot created and removed within one tick, a detached impact, an effect outside `fxN` or a mod without the expected shadow convention can be absent. Nested effects, tints and dynamically attached visuals may differ from the game. The level renderer is unchanged.

## Reading the height

**Height** is the negative of the recorded `body_y`. In this coordinate system, positive Y points down. A character with `body_y = -140` shows **Height 140**. Positive `body_y` produces a negative number so below-ground motion is preserved. Nonzero heights appear on the map when space permits. Inspect shows the numeric height and signed field, including zero. Pin `body_y` if you want the raw value in the table and labels.

The ring marks ground `x, y` and the line leads to the lifted character. The actual displayed body transform takes precedence over the height field. MAIN sometimes assigns `body._y = body_y` and sometimes includes `body_table_y`. Adding both the raw height and the offset would lift the same sprite twice. When they differ, Inspect also shows the local body clip offset. Root scale is applied once and the image is drawn about the authored registration point. Ground depth still determines ordering, even while a character is airborne. Orbs and pickups retain their own offsets.

## How frames are chosen

| Available evidence | Playback |
| --- | --- |
| Outer clip and named `body` counters | Match the movie length, root frame, body symbol and body length. Select the exact recorded 1-based body frame. |
| No named body, one unnamed moving child with a matching recorded length | Select its recorded `child_frame`. |
| No body or child counter | Keep only the supported outer artwork. No animation is advanced by the session clock. |
| Root-only pose | Use the recorded root display list. |
| Verified level actor with several moving children and no individual counters | Use the recorded outer frame with frozen subclips. Inspect marks this as `(root only)`. |
| Unavailable or ambiguous art or incompatible counters | Use the standing sprite, portrait or marker. The report summarises unmatched samples. |

Each action uses its own display list, local dimensions, equipment selectors and facing. A weapon may be absent on a strike, transition or beefy pose. Empty artwork during a death flash or introduction stays empty instead of inserting a standing pose. A missing or inactive enemy disappears by default. **Follow slot** can then show a new occupant on the same tick. No death transition is inserted between IDs. A zero health value alone does not cause disappearance.

The helper reads local PAKs after normal exit. It never executes the embedded ActionScript. Secondary motions require a measured selector and compatible artwork.

## Why a character can be blank

With **Character animations** on, select the entity in **Entities**. **Inspect** shows **Blank frame** when the matched timeline has no drawable body at that point. Studio keeps the ground marker and recorded values. A nonzero HP value can coexist with `alive = false` or an empty image. A blank frame by itself cannot establish that a death or despawn occurred.

For example, in level 53 the game creates six painting objects. The script `f_InitArt` registers each as active while initially setting `alive` to false. The paintings can be switched to a visible pose and later returned to `blank`. A separate example is the brief transparent frame between two visible frames of a death flash. Some frames have an explicit `blank` label and others are empty steps inside named animations. The renderer checks the recorded pose, ignores collision guides and shadows, and requires an empty display with no reported decoding error. A missing PAK or unmatched frame takes the fallback path instead. Dynamic effects created by scripts may still be visible in the game.

Counts in the report are **actor samples**. Six blank actors on one simulation tick add six samples, while identical empty images share a single transparent tile.

### Local observations

The supplied Crusades level 30 script attaches `e_boss` and loads `efrost2`. That alias requires the verified scene revision, a seven-frame actor and the matched asset fingerprint. The beetle uses its own movie. The supplied normal player movie has 257 frames and the alternate movie has 258. These counts are checked against decoded movies, never assumed as universal constants.

The matching MAIN's `f_StrongKillbind` sets eligible enemies to zero HP, disables drops and selects `hitground1`. For humanoids it calls `f_EnemyDie` immediately. Its non-player removal path marks the actor inactive, clears the slot, selects `blank` and removes the shadow. Already dying enemies and special actors can follow different paths. Studio reflects the observed state without classifying player behaviour.

## File format and performance

The optional `unnamed_frames=1` setting requires `animation_frames=1`. It reads at most 32 direct siblings when the named body is missing. The reader checks clip type, parent, frame range and uniqueness. A failed or ambiguous traversal leaves the fields absent. It uses the existing tick callback and the same verified playhead fields as the body. It installs no extra hook. Set `unnamed_frames=0` to disable that extra pass. The previous plugin can still supply the principal actor and body counters.

The helper indexes active appearances and requests only observed poses. Identical pixel images share a sheet location. The manifest's `sprites[].animation` indexes `animations`. Each set has the outer frame count and a map of poses by root frame. A pose stores the authored label, body count or child period, and 1-based tiles. Each tile references a PNG sheet and stores its normalized UV rectangle and local world bounds, which may lie entirely to one side of the pivot. The optional `blank` flag denotes empty artwork. The inspector and the world view use the same tile.

New PNG sheets are 512 pixels square with transparent gutters. Consecutive action steps are stored near one another. Studio also reads the larger legacy sheets. There is no session-wide pixel or PNG allowance and no cutoff after 8,192 attempts, 32,768 animation entries or 65,536 requests. The helper still requires valid assets, available disk space and a valid manifest. Studio validates each page and keeps a cache of recently used textures. It presents a new tick and its textures together.

**Split for sharing…** lets you edit the limit in MiB. The default is 20 MiB (20,971,520 bytes) per part, including its 128-byte header. Keep all parts together.

## Checks and diagnosis

- Open **Session → Embedded artwork** and check the animation frame count. If it is zero, check the artwork helper report for missing PAKs, mismatched hashes or omitted frames. Ensure you opened the artwork copy and that both character toggles are on.
- To compare a jump with video, select the player, pause and step one tick at a time. Check the ring, signed field, body offset and body counters. Compare the same ticks again in reverse. On a held frame, the pose should remain fixed.
- For a slot handover, compare **Follow enemy** with **Follow slot**. Active-only display hides inactive entries. Inspect and slot history remain available independently of a visible pose.
- In the source package, run `cargo test --locked` in the Studio project. To exercise real artwork with the matching 257-frame player and 25-frame beetle, set `CT_MOTION_DATA` to the folder containing `game/player.pak` and `game/ebeetle.pak`. Run `cargo test --locked --lib local_animation_frames -- --ignored --nocapture`. The C++ test `tests/attributes_test.cpp` covers valid, named, ambiguous, invalid, cycling and wrong-parent child lists using synthetic memory.

The production binaries are Windows cross-builds. Launch and exit emulation, local PAK rendering, offline replay and synthetic native reads have been tested. Live Windows timing and the additional unnamed-child observation still need confirmation on the supported executable.

## Nested playback and modded effects in 0.6.6

The reader samples the FX display list. The helper checks the recorded root and child counters against the matched PAK. An absent child timer cannot establish a new animation cycle.

A sprite can move even when every playhead stays fixed. Studio recognizes a direct `this.body._rotation = _parent.<field>` assignment on a single visual branch. It transforms around the authored pivot and accounts for a mirrored wrapper. Other scripts are left uninterpreted. The button selector recognizes the literal `u_temp` assignment and `f_GetButtonArt` call, keeping glyph and wrapper time separate.

The supplied Troll Mod game files pair `e_cornboss` with `ecorn.pak` in `v_level10` and numbered scorpions with `escorp.pak` in MAIN. Legacy matching checks the owner and target SHA-256 values, the observed clip length and conflicting replacements. New recordings also request the hash of the alternative file.

In this mod a projectile hit can allocate a new `impact_general` clip. It selects the projectile type and runs an independent burst at the impact position. The King also uses `explosion4` for large attacks. The recorder checks the effect instance, current selector and child playhead. Studio does not convert projectile disappearance into a measured hit.

Only recorded explosion samples are displayed. The projectile disappearing, changing type or touching a boundary does not create an explosion.

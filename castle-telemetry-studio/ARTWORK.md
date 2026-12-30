# Artwork and BSP geometry in 0.7.8

Install the recorder DLL and its matching helper EXE in `CastleCrashers\plugins` with **cc-plugins**. Studio can stay closed while you play. On a normal exit the recorder finishes the original `CastleCrashers\telemetry-logs\*.cctlog` and stops. The game no longer starts an artwork job when it closes.

Keep both the regular and playback packs in `resource_packs` beside Studio. The Windows ZIP includes a pair for each supported edition.

Use **Manage recordings…** to choose the gameplay log. **Open original** skips the cache and the artwork prompt. You can keep this view open alongside the same recording with artwork in another tab. You can also use **File Explorer** to open a shared file.

## Loading artwork

Open the original gameplay log. By default, Studio automatically uses valid local artwork when you reopen it. If there is no valid cache entry, Studio asks **Cache artwork now?**

- **Cache artwork now** prepares artwork from installed playback packs. It adds **0 bytes** to your log.
- **Continue without artwork** opens the gameplay data. You can add artwork later.
- **Open artwork copy** appears only when Studio finds a matching older `-art.cctlog`, including copies in `telemetry-logs\with-artwork`. Studio opens that copy only when you select it.

You can switch tabs while Studio indexes a recording or prepares its artwork.

### Missing artwork

A missing pack entry means Studio could not find that filename in the selected pack. It does not establish that you edited the game. The recorder can check both a numbered enemy file and its family file. If a single numbered file is missing from an otherwise verified match, Studio can use an installed copy with the same name and recorded SHA-256. For Troll Mod recordings with `efish2.pak`, keep the Industrial Prince **playback pack** installed alongside Vanilla and Troll. You can keep playing Troll Mod with the auto-restock map.

1. Choose **File → Auto artwork** to try your installed packs. If you already see **Check game files**, continue to the next step.
2. If the packs cannot supply the artwork, choose the `CastleCrashers\data` folder used for this session. Select **Check PAK hashes**. Checking files leaves the recording unchanged.
3. Review the SHA-256 results. Studio blocks the copy if hashes disagree or a file with a recorded hash is missing. Older logs may allow a match by name alone. Check that the game and mod versions are right before accepting those matches.
4. Choose a new filename and select **Use this folder and build copy**. Studio rechecks the files, opens the new copy and leaves the original untouched. Where possible it links resources already in your packs and adds only the missing ones. Check the results for skipped artwork.

After a crash, wait for the game to close and choose **File → Recover log** before loading artwork. Studio saves a separate copy up to the last recoverable tick. It can then load artwork for that copy. Artwork cannot restore missing events or placements.

## Sharing artwork

- If Studio loaded all the artwork from packs, share the original gameplay log with anyone who has those same packs.
- If Studio built a copy using game files, share that copy. Recipients need any packs listed under **Resource packs**.
- To include the linked artwork in the file, open the recording with its required packs installed and choose **Resource packs → Save self-contained copy**. Sound playback still uses the regular packs.

## Recording preferences and storage

In **Settings → Recordings**, choose whether to **Reopen the previous recording when Studio starts**. The two artwork options are independent and both start on by default.

- **Use cached artwork when opening recordings** loads existing local artwork automatically.
- **Ask to cache artwork when none is available** shows the prompt for an uncached log.

Studio keeps generated artwork in a private local cache with a **512 MiB** limit. Entries expire after **30 days**. Pause playback and wait for file operations to finish before clearing files. Release the button or move away before two seconds to cancel.

- Hold **Clear artwork cache** for two seconds to free space. Open tabs, recordings and installed packs stay intact. You can cache the artwork again next time.
- **Clear telemetry logs…** permanently deletes **every file and subfolder** under the selected `telemetry-logs` folder, including artwork copies and unrelated files. The folder itself stays in place. Back up anything you want to keep, close Castle Crashers, check the displayed path and counts, tick **I confirm Castle Crashers is closed**, then hold **Permanently clear telemetry logs** for two seconds. This cannot be undone.

## Optional game startup check

Open **Check for updates** in Studio and tick **Check when Castle Crashers starts**. This setting starts off and applies to your Windows account. The DLL starts the matching helper for this check even if Studio is closed or recording is disabled. The helper checks GitHub release information and shows a notice if a newer stable version is available. It sends no recordings, paths or player names. To install an update, close the game and select **Check for updates** in Studio.

## Enemy and boss rendering

Studio compares the allocation cookie and recorded display depth of each actor with the level tree at that tick. When a loaded movie has a different frame count from its level placeholder, Studio excludes that branch from the level dictionary. This prevents unrelated level shapes from being drawn over an enemy. Character sprites still come from the matched actor artwork.

For actors made from the level’s own symbols, the recorded display tree supplies the shape placements, transformations and nested frames. Studio draws these at the actor’s depth, once. Keep **Character sprites**, **Character animations** and **Apply body height** on for this view. **Level artwork** can be switched off independently. Hiding an entity category also hides its corresponding level branch.

An authored mask clips subsequent siblings through the specified depth. It does not draw as a visible shape. The Art library marks mask rows. A mask can be previewed independently of the game view. Masked leaves use the active paths and their relative transforms. If the viewer cannot use a required mask, the affected art may be absent. External movies with an indistinguishable symbol layout and script-only colour changes can still be ambiguous.

## Art library

In **Positions → Art library → Art**, choose **Level** for scenery and skies or **HUD** for the game interface, screen filters and the pointing hand. A click selects artwork in the current tab. Double-click to select the frontmost visible piece across both tabs. Shift-click selects a shape inside a sprite. Right-click a row and tick **Disable all of this type** to hide every copy. Untick it to restore just the copies that were visible.

**Gameplay only** keeps the view in place. Use **Display → Guides → Entity labels** to show or hide labels by category. **Height guides** draw over the other overlays when enabled. **Off-screen arrows** start off and can be enabled under **Camera and guides**. This leaves the game’s own pointing hand alone. To hide the white selection circle, untick **Display → Camera and guides → Position markers**.

**Art → HUD → Pause menu** lists symbols from a matching pack even for older recordings. To replay the actual in-game menus, make a new recording with **Menus and HUD** enabled (`screens=1`) under **File → Recording settings (INI)**.

Open **Positions → Art library**. The panel docks on the right. Drag its left edge to resize it. The preview stays above the list. Select **Sprites** for movie clips or **Shapes** for individual pieces of vector art. You can search by name or numeric ID, including unnamed objects.

| Control | Effect |
| --- | --- |
| **Symbols** | Lists the definitions for this scene and tab. Uncheck one to hide all its uses in the world. |
| **Placements** | Lists the objects in the active tab on the selected tick in hierarchy order. Incompatible movies are excluded. Uncheck a row to hide just that placement and its children. Hover over it for depth, parent and coordinates. |
| **Disable all of this type** | Right-click a sprite or shape in either list and tick this box to hide every copy in the scene, including copies outside the current search. Untick it to restore the copies you had visible. Individually hidden placements stay hidden. |
| **Show matches**, **Hide matches** | Change the rows matching your search and type filter in this tab. |
| **Reset visibility** | Clear the current scene’s symbol and placement filters. Recorded visibility still applies. |
| **First**, **Prev**, **Play** or **Pause**, **Next** | Control the selected artwork independently. Scrub the frame bar, change speed or turn off **Loop** to stop at the last frame. |

Click a row to keep its preview selected. Static shapes each have their own row and preview. If a single-frame container has a moving child, the selector above the preview lets you inspect that child inside its parent. A preview can show art that was hidden during play. Preview controls never alter the recording, its playhead or the game. Filters reset on scene change or file open.

**Level artwork** is on by default. **Display → Guides → Entity labels** controls text separately for each category. Uncheck **Animal orbs**, for example, to keep their sprites visible without names. Use **Disable all** or **Enable all** to change all categories. Untick **Entity labels** to hide your chosen labels and tick it again to restore them.

## Recording the scene

Keep **Level scenery and placements** enabled (`scenery=1`) under **File → Recording settings (INI)**. This is one of the 47 standard rules. The recorder samples the level display list on each simulation tick. Each shape instance has its own transform and order. A clip can hide its descendants.

Studio reads reusable shape and sprite definitions from matching resources. It draws the visible leaves in the recorded tree, including background siblings where available. It does not advance scenery by elapsed time, assume that a pickup is present or manufacture missing bomb impacts.

Earlier captures can have a limited art list, a single image, or just named direct clips. A new artwork copy can add definitions from matching files. It cannot add unrecorded placements, hidden states, camera positions or playheads. A missing or incomplete tree leaves a gap. A missing picture alone is never evidence that an object was absent in the game.

The placement reader is experimental. Check the first new recording against the game before relying on it. Some external sky movies, bitmap fills, masks, text, colour effects and objects loaded from other PAKs can be missing or look different.

**Live values** opens alongside **Positions** when more than four additional fields are selected. **Focus** shows one actor and **Compare** displays several. Follow by slot or by individual ID. The display checklist changes only the viewer.

The viewer uses measured damage numbers and explicit critical status when available. It omits unavailable numbers instead of cycling digits. Supported hit faces use the recorded `face_hit1` or `face_hit2` selection. Sword locks require both recorded anonymous child playheads. Rebuilding artwork cannot restore readings absent from the recording.

See [body height and animation playback](ANIMATION.md) for frame selection and [actor attributes](ATTRIBUTES.md) for targeting, weapon stats and pickups.

## How Studio matches game files

The recorder’s writer looks for candidate PAKs directly under `data` and below `data\levels`, `data\game` and `data\maps`. It supports nested folders, skips Windows reparse points and limits its search to eight directory levels and 80,000 entries. Filenames are compared without the extension, ignoring ASCII case. A recorded script folder can help distinguish same-name files. The recorder never uses script strings as file paths or commands.

The writer records SHA-256 fingerprints for uniquely identified inputs, including MAIN, levels and actor movies. It caches each digest by path, size and last-write time. Fingerprinting works even without the helper. A match identifies a candidate file on disk. Avoid changing mods while recording.

Studio compares the recorded fingerprints with the available playback resources. When you choose a data folder, **Check PAK hashes** reports verified, missing, ambiguous and mismatched files. It marks unverified matches as **name only**. A folder check is valid only for the selected recording and files. If they change, Studio asks you to check again before saving. A new copy keeps the original gameplay and RNG streams.

## What the built-in renderer can reproduce

The reader verifies one bounded Steam ZIP/NREC member and its checksums in
memory. It reads FWS and CWS display lists. Some files declare a short FWS
length, so parsing follows tag sizes inside the verified container. Some nested
clips have inaccurate frame counts. The reader uses the actual ShowFrame tags,
plus a single implicit frame for a clip containing placements and an End tag.
The root frame count must still agree.

Studio reads vector shapes and sprite display lists, including the outer stage. The selected `game` frame supplies the scene bounds and the direct-item index. Stage symbols are kept separately so a background can be inspected even when it is a sibling of the world. A static shape can have many distinct placements. A sprite may reuse the same shape over multiple frames. Studio draws recorded leaf instances with the composed transform and inherited visibility at that tick. The isolated preview uses the selected definition and playhead. It can step through frames while the session is stopped. No ActionScript runs.

Level frame 2 supplies the authored collision segments (`bsp1` and `bsp2`)
and waypoints (`trailnode`). The parser recognizes two simple literal
`n_type` assignments. Unrecognized types default to zero. These lines precede
runtime preprocessing. The automatic path does not merge separate native BSP
PAKs or model collision changes. A map may contain no lines.

The PAK and its decoded member are each limited to 32 MiB. The world texture cache has a 192 MiB target. A shape raster is limited to 2,048 pixels per side and roughly 2.1 megapixels. Sprites in the independent preview have a 512-pixel cap. Large assets can look soft at high zoom. The local build requires no game files.

## Character sprites

The following steps describe standing fallback art. Studio collects
active appearances from tick snapshots, keyed by context
and actor UID. It uses the last appearance for that life. Recording the same
appearance for another slot or another UID never transfers the old state.
Players and NPC allies use their own role when matching. Enemy slots and
boss slots remain compatible with **Follow slot**.

1. For player-family actors and human enemies, prefer `data/game/player.pak`.
   The parser looks up the root frame label `stand` or `beefy_stand` and its
   named `body` instance. It freezes the first pose and follows nested
   transforms, masks and tints. No ActionScript is executed.
2. The supplied player movie contains literal calls of the form
   `_root.f_Weapon(this)`. The reader recognizes the complete instruction
   pattern. The supplied MAIN defines the following one-based selectors.

   | Callback | Recorded property |
   |---|---|
   | f_Helmet | helmet |
   | f_Shield | shield |
   | f_Belt and f_Emblem | emblem |
   | f_Weapon | weapon, for normal poses only |

   Beefy actors always omit the weapon. Changing only their weapon does not
   create another image. A normal weapon change selects a different pose at
   the recorded tick. No weapon identity is inferred from the helmet.
3. A compatible `player_new.pak` can supply unresolved poses. The fallback
   portrait uses the classic helmet frame of `hud1.pic.pic` in MAIN. The
   graphics mode, scripted repaints, runtime colour changes, animation
   timing and facing are not reconstructed. Custom or obfuscated callbacks
   can prevent recognition.
4. Special characters use their recorded spawn family or clip instance name.
   Older logs can recover a family from the paired entry and return of
   `f_NewEnemy`. The common `e_troll` to `etroll.pak` convention is also
   supported for other e_ names, with an explicit scorpion alias verified in
   MAIN. The renderer tries stand, idle, walk, normal and wait labels in order,
   taking one static frame. A previously unseen layout can still need a custom
   manifest. Characters without a suitable match retain their labelled marker.
5. The inspector recognizes the War Machine and Barbarian Boss. A readable
   boss meter or true boolean boss property can identify other bosses.
   Health and slot number alone never classify one. The displayed camera
   centre and positions still come from telemetry.

The supplied Crusades 2.1 level 5 provides a narrowly scoped compatibility
case for logs predating instance names. Its PAK SHA-256 is
`b076f00b53681dbdeb9483a08d7404bd744d1c0019a0b828c6cd99d909f8d9bb`.
In the decoded frame-1 script the sixth waypoint spawns the War Machine at
(4500, −500) and Barbarian Boss at (4600, −500). Waypoint 13 spawns another
Barbarian Boss at (11700, −900). The two creation functions attach
`e_warmach2` and `e_barboss2` and load their identically stemmed movies
without the underscore. These matches require this exact level fingerprint,
the correct scene, a successful insertion on that tick, exact coordinates
and absent identifying appearance fields. They are inferred from script
evidence. New captures read the clip name directly.

Studio builds only the required poses. Full-body standing sprites use a maximum side of
144 pixels, special sprites 240 and portraits 104. Identical PNGs share a
blob across roles and lives. There is no run-wide count cutoff for standing
outfits, character lives, families or generated rules. Studio prepares the artwork when you load it.

### Level actors and alternate file names

If an actor is a direct named placement in the recorded level's game clip,
Studio checks the level fingerprint, unambiguous symbol name and frame
count. It renders a nonempty observed pose for the preview and excludes
the matched instance from freshly built backgrounds. A frame with several
unmeasured moving children shows the recorded outer pose only.

Some vanilla scripts attach a placeholder and load a differently named movie.
The following rules require the recorded script owner and matching asset hashes.
An incompatible replacement cannot silently use the known vanilla rule.
The source lists the fingerprints in `src/artwork/aliases.rs`.

| Script owner | Instance | Loaded asset |
|---|---|---|
| Level 10 | `e_cornboss` | `ecorn.pak` |
| Level 21 | `e_poop` pool | `ebatboss.pak` |
| Level 50 | `e_boss` | `ewizard.pak` |
| Level 53 | `e_boss` | `epainter.pak` |
| Level 55 | `e_boss` | `eundead.pak` |
| MAIN | `e_scorpion` pool | `escorp.pak` |
| MAIN | `ufo` pool | `ufo.pak` |

To refresh existing artwork in a separate copy, select **File → Auto artwork** and check the matching data folder. An old embedded scene is eligible for a symbol-table refresh only when the recorded PAK fingerprint, local bytes and previous source agree. Rebuilding artwork cannot add readings to an older log.

## Custom artwork

Choose **Embed artwork…** for hand-authored manifests.
Sprite-only manifests replace sprite rules while keeping the existing scene
layers and geometry. If any selected manifest specifies scenes, Studio builds
a fresh asset set from the selection. Include every desired scene in that
case. Manifests for the same scene combine their layers and geometry. The
first matching sprite rule wins. Select the correct mod assets for each ID.

### Optional developer tools for custom manifests

The commands below refer to the separate Python workflow included in the
source package. Use it to select custom symbols and fine-tune artwork.

For this optional workflow, install Python 3, the `blowfish` Python package, Java, and a
Castle-Crashers-capable JPEXS build (the tested one is worstcc's 26.6.0 nightly
3741 fork). The standard profile is appropriate only for ordinary example SWFs.
The Python tool includes ethteck's MIT-licensed PAK decoder with its license. See
`tools/vendor/LICENSE.ethteck`. No PAK is changed and no ActionScript is executed.

Substitute your local paths in this example.

```
python tools/prepare_art.py "data/levels/level21.pak" --ffdec "ffdec/ffdec.jar" --scene level21 --output prepared-level21
```

It finds nested authored `game` instances, exports one static frame (3 if it
exists, otherwise 1), and extracts BSP endpoint objects/waypoints from frame 2.
`prepare_art.py` in 0.2.1 also handles retail PAKs whose embedded FWS length
ends before the game sprite. It verifies the top-level tag boundaries and frame
count and corrects the length in the temporary SWF copy used for export.
`--frame` and `--sprite-id` override the selection. Generated images are scaled
to at most 4096 pixels per side while retaining their world bounds.

The generated manifest contains `art.png` and positions in game world units,
positive Y down. PNG crop alignment is based on static shape/display-list bounds.
Verify it against a live capture. Filters, masks, text, script-created scenery,
external assets and unusual custom tags can require an adjusted manifest.
Frame-2 geometry is the authored geometry before snapping/BSP preprocessing.
The Python tool recognizes endpoint children named `bsp1`/`bsp2` and waypoint children
named `trailnode`. Simple literal `n_type` initializers are decoded as constants.
Other initializers remain type 0. It does not run those initializers.

For native collision geometry, pass a BSP PAK to the same Python tool and import the resulting `.pdag` file.

```
castle-telemetry-studio import-bsp prepared-bsp/level21.pdag --scene level21 --output collision-level21.json
```

Choose the collision manifest together with a level-image manifest when embedding.
Use the native geometry instead of duplicate authored lines when both are present.
Native PDAG parsing supports both endian variants and includes waypoint positions.
It does not capture runtime waypoint hit state or dynamic collision changes.

For a static entity sprite, explicitly select a symbol and frame from the matching PAK.

```
python tools/prepare_art.py PLAYER.pak --ffdec ffdec/ffdec.jar --sprite-id VERIFIED_ID --frame VERIFIED_FRAME --role player --match "{\"p_type\":1}" --size 45 65 --output prepared-player
```

`VERIFIED_ID` and `VERIFIED_FRAME` are placeholders to replace after inspecting that
PAK. No universal ID is claimed. Enemy/allied rules use roles `enemy` and `ally`.
A single static neutral pose can be used for every appearance of that type.
The rule can test any recorded appearance property. It never follows animation.
A composite character assembled by scripts may need an explicitly prepared PNG.

## Manifest example

```
{
  "version": 1,
  "images": [{"id": "knight", "file": "knight.png"}],
  "sprites": [{
    "image": "knight", "role": "player", "properties": {"p_type": 1},
    "size": [45, 65], "pivot": [0.5, 1.0]
  }],
  "scenes": []
}
```

An optional sprite `scene` restricts it to a scene name. Empty properties match
any entity of that role. Put specific rules first. Size is in world units, pivot
is normalized within the PNG. Scene names match the recorded asset name exactly.
A scene layer is `{"image":"id","rect":[left,top,right,bottom]}`.
Lines use `{"a":[x1,y1],"b":[x2,y2],"kind":2,"label":"optional"}`.
Points use `{"xy":[x,y],"label":"Waypoint 0"}`. Layers and geometry stay aligned
with the same camera-centred coordinates and drag/zoom controls as the actors.

PNG paths must resolve inside the manifest's folder. Shared bundles strip these
paths. The reader verifies the declared manifest range against the actual stream and parses it incrementally. The writer uses a four-byte nonzero length for ordinary manifests. A zero length introduces an eight-byte little-endian length for large manifests. Old readers may reject large bundles. The PNG stream is separate and each image is checked before use.
Studio verifies hashes when opening a file and on page reads. These checks apply
to individual images regardless of how many are in a session.

The recent texture cache targets 96 MiB. The selected view can pin up to
256 MiB of decoded RGBA pixels. GPU overhead, the old frame during a seek,
the manifest, the timeline and temporary buffers are additional. Conversion
requires space for the output and temporary PNG data. If disk space runs out,
keep the original and retry with sufficient free space.

### Command-line bundling

```
castle-telemetry-studio bundle capture.cctlog --manifest level/manifest.json player/manifest.json --output session-with-art.cctlog
castle-telemetry-studio split session-with-art.cctlog --output parts
```

## Large level images

Use Studio 0.2.2 or later for images and manifests larger than 1 MiB.
The viewer reads large assets over multiple container frames. If the GPU
requires smaller textures, the viewer scales its display copy and keeps the
world rectangle and original PNG intact. Where the computed SWF bounds disagree
with the PNG dimensions, the Python importer checks the frame origin against JPEXS’s
unit-zoom SVG export. This corrects the nested-clip extent in level 14.

## Verified and pending

Levels 14, 40 and 58 were checked with their matching BSP PAKs. The offline
reader found the frame-3 static sprite and frame-2 geometry in each level.
The authored overlays contain 45, 8 and 114 segments respectively. Their
inline integer assignments supply the line types shown in the viewer.
Their packaged BSPs contain 61, 11 and 233 segments respectively, with 0, 6 and
8 waypoint records before the terminator. The non-console branch of the level
scripts selects frame 2 and calls `f_InitLevelBSP`. The separately packaged BSP
segments are a reference overlay. Exact agreement with live movement and
camera framing still needs a recording from these levels.

The supplied worstcc LEVELBSP example exported one static image, 51 authored
segments and three waypoints. The accompanying bspexample PAK also decrypted and
parsed through the native geometry path. Format tests cover embedding, image
byte deduplication, splitting, round-trip reconstruction and overwrite refusal.

For the character and recording checks, see VALIDATION.md. Static image
alignment with a live camera in every graphics mode remains unverified.

## 0.6.13 evidence from the supplied vanilla files

### Placements and visual state

* In MAIN frame 2, `f_ScorpionToss` at line 32528 rotates the second body using horizontal toss speed, reverses the sign with the root facing and writes the outer body Y. In level41 frame 1, `f_AntlionPit` at lines 469–472 deactivates a victim, removes its shadow and selects `fall`. It does not zero `body_y` there. At context 24 tick 18085, UID 6149 was still on root frame 4. Its ground Y was −707, its body offset was −210.5 and the innermost clip had matrix coefficients near −0.174, 0.985, −0.985, −0.174. By 18099 the root was on frame 6 with a different 53-frame child at local Y −0.95. The stale field still read −196.5. Studio now uses that replacement clip at its recorded position. The raw variable stays available for inspection.
* The same actor tree mechanism handles the level50 Wizard. At 33659 the shield branch in EWIZARD is sprite 31 → 30 → 18 → shape 16. The inner shield is at frame 3/4, independently of the actor's 3/24 pose. At 34216, pose 16/24 has a 145-frame child with individual fragments hundreds of units apart. The viewer now rasterises separate leaves instead of squeezing an entire dispersed pose into a single atlas tile.
* At 25176 the Painter was inactive with zero HP. The visible root was at frame 5/6 and its finishing child was still at 146/205. Studio includes visible measured finishing frames even after the actor stops thinking. Alive, active and health values are unchanged.
* EPAINTER sprite 12 chooses a colour on its first frame with `gotoAndStop(_root.p_game.e_boss.mode2)`. In the supplied context 24, the Painter's brush is on frame 7 of 10 at 23342–23346 and 23349. At 23623, sprite 12 and sprite 44 remain on frame 8 while `mode2` is already 9. The observed tree selects the actual colour. No incrementing animation counter or current-mode substitution is used for that branch.
* A weapon swap uses MAIN `f_GetWeapon`, which spawns type 14 with the outgoing weapon and starts `toss`. FX sprite 881 at frame 409 selects a weapon inside `item.body.body`. Its child 875's enter-frame handler rotates `item.body` by −25.7 degrees and moves the pool object horizontally. In the supplied vanilla movie, the chain is 881 → 834 → 812 → 811. The level53 example in slot 183 shows weapon 51 at frames 409 through 426 on ticks 25097–25114. The older recording includes the rising and falling offset but lacks the deeper transform. New `visual_tree` pages preserve the matrix. This is a capture feature. The viewer has no rule that infers a rotation from those frame numbers.
* The level53 paint effect uses a 71-frame body, an 80-frame inner clip, a 43-frame shrinking clip, a 17-frame loop and a mode selector. FX sprite 129 stops on an empty frame 43. Its earlier position is also script-driven. At 23413 there were 36 `paintswirl` records. The older log does not contain the 43-frame playhead or all transforms. A generic layered visual tree records those for new sessions.
* In FX, root frame 53 contains clip 881. Its selector 834 has separate item frames. Frame 9 uses variant clip 609. Variant 12 contains coin clip 606 with 18 frames. Other selectors, including 1, 30 and 100, have nested animation too. The DLL captures complete visible pickup branches instead of choosing a single item type. At 22806 the old sample reports the outer frame 83/456, type 9, variant 12, with no inner coin playhead. No elapsed-time estimate is used.
* MAIN `f_GetPickup` creates a separate HUD transfer for certain currency pickups. FX clip 881 labels frame 379 `flytohud`. `f_SlideGoldToHud` moves the transfer towards the HUD and shrinks it. In the old Painter recording, UID 11569 decreases from 100% to 76.24%, 52.48% and 28.72% at ticks 25387, 25395 and 25403 respectively. That shrink is intentional. The legacy sample lacks the complete moving display coordinates. New recordings preserve the displayed position separately.
* The supplied executable has SHA-256 `c3c9e0aa7a59dc390841c80c63f894719a8618d6ac4cd786ea84c148eac2f75e`. A build-specific index of 1,214 string offsets lets the importer resolve supported literal English assignments offline. The ending scene at 35532 places sprite 100 on its first frame with `text1.ntext=349`. The local English entry supplies the missing programming and game design credit. The same scene includes sky6 on frame 13 of 15. The release contains offsets only.

### Evidence for sources and attacks

MAIN `f_EnemyDie` at 8538 handles preassigned weapons and item types before various random paths. `f_RandomItemSpawn`, `f_RandomGoldSpawn`, `f_RandomTreeItem` and `f_GoldDrop` appear near 14915–15024. `f_HitBarrel` chooses a supplied type or rolls a food item. A direct call to `f_ItemSpawn` alone is insufficient to identify the original decision because a supplied type 9 can also randomise a variant. New checkout evidence stores the enclosing dispatch chain and, on supported direct paths, the caller's item and weapon fields before clearing. Explicitly observed zero or undefined, an assigned value and an unreadable value have distinct meanings. Modded MAIN names are useful clues only. No attribution is inferred from a nearby kill or a random draw at a similar time.

The supported MAIN SHA-256 is `94f390e083bf4a188d41bd7b59030ee99e51129e192ef3ba17952b46dfc14f96`. Its `f_MeleeCheckHit` at 16306 receives top, bottom, left and right in arguments 7–10. `f_ProjectileHit` at 21218 uses a transformed width and different vertical checks for player targets. `f_MagicExplosionCheckHit` at 21654 compares ground distances to 60 and 30. `f_StompCheckHit` at 21719 compares 60 and 20. `f_ExplosionCheckHit` at 23676 uses per-object ranges. In level30 sprite 479, frame 58 reaches `f_FireBurn` from a geyser. MAIN `f_FireBurnHit` at 27456 uses the live zone width and a ground Y difference below 10. The overlay shows those spatial inputs. It does not evaluate elevation gates, immunity, ownership decisions, cooldowns or damage logic.

## Artwork revision 2 in 0.6.12

The importer regenerates older world dictionaries only after a single matching PAK hash is verified. The event streams are independent of the embedded art. The guide display compares authored depths of the innermost game clip between frames 1 and 2. It uses the symbols containing `bsp1` and `bsp2` or `trailnode`, composes transforms, keeps repeated placements and rasterises each distinct marker and tint once per scene. Other changed graphics are separate from playback. No guide label depends on an enemy slot or a gameplay function. Plain line and point fallbacks apply if a marker definition cannot be drawn.

A world with `art_revision = 2` can also carry text and bitmap leaf definitions. Tags 11, 33 and 37 use a sequence of RGBA, six little-endian f32 coefficients, a little-endian u32 byte count and an embedded glyph SHAPE. These internal records contain used glyphs only. DefineFont2/3 supplies glyphs, advances and vertical metrics. Editable fields use the initial string and single-line alignment or explicit line breaks. No HTML, shaping engine, automatic wrapping, font substitution, password text or ActionScript execution is used. Unresolved variable bindings, common localisation placeholders and numeric editable defaults are skipped. A visible text symbol proves placement, not a script override. The tag 148 reader recognises the checked single-plane 64 × 64 monochrome LXIP layout seen in the supplied files. Other formats are left out.

Orb shadows are separate `orb_shadow` rules keyed by recorded root frame and total. The artwork comes from the static unnamed background in the follow pose and is included only where that instance is present. No moving-body offset applies to the shadow. The button reader recognises the short direct `body.u_temp` assignment as well as the existing constant-pool selector. No gameplay code runs in Studio.

Screen shake uses `camera_state.rot` in degrees, about `(-camera_x, -compensated_camera_y)` in level coordinates, with valid bounds and no ride override. It is a viewer option. It does not change camera records or simulate intermediate frames. HUD overlays remain upright.

For map capture, the plugin checks a loaded scene after resolving the loader. When gameplay has no world, an actual `loader.map` movie clip with a verified native parent chain can serve as the display-tree anchor. The scan includes stage siblings and does not use the gameplay pool name filter. The camera record and enemy slots do not get a fabricated world pointer. The viewer still requires a complete tree. Older map ticks without samples can be inspected in a separate, opt-in preview.

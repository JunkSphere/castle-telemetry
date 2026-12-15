# Inspecting actors in Castle Telemetry 0.6.11

## Ordered actor changes in 0.6.11

The default settings under `[telemetry]` enable `intra_tick=1`, `all_attributes=1`, `rng_enabled=1` and `combat=1`. For fewer change rows, choose `all_attributes=0` and put direct fields in `properties=`. That list also controls fast snapshot fields. Keep the coordinates and health entries. Set `intra_tick=0` and restart for snapshot-only capture. Changes can increase recording size and CPU cost.

The new observer reads changed direct properties of identified actors during a gameplay tick, including custom mod fields. It checks both identity and allocation after each assignment. It cannot guarantee coverage before identification, inside nested arrays or other objects, for local variables, or when the engine bypasses the observed setter. A partial trace warning means the rows may be incomplete. Older recordings do not contain this order. No PAK or script edits are needed.

For Studio 0.6.0, see [body height and animation playback](ANIMATION.md) for the controls, frame selection and optional unnamed clip readings.

Capture a new run using `actor-motion-1`. Open the resulting `.cctlog` in Studio. The `-art.cctlog` copy includes matched character and level artwork. You can inspect the original while the artwork helper runs. Reprocessing older recordings can add images when a matching selector was saved. It cannot recover an unrecorded property, target or function argument.

## Read an enemy's assignment

Choose **Display** to control all labels, or select an enemy and open **Inspect → Targeting**. The three checkboxes are independent. They change the labels and table without changing the recording.

| Checkbox | What Studio shows |
| --- | --- |
| Priority number | The actor's own `priority` value on that tick. This is available independently of the role inference. |
| AI role | A description of a standard chasing assignment when there is enough evidence. |
| Current prey | The target matched to the actual `prey` reference at the current tick. For example, P1 #2 means player slot 1, recorded entity ID 2. A identifies an NPC ally and E an enemy. |

| Recorded priority | Standard role |
| --- | --- |
| 1 | Chaser |
| 2 | Primary assist |
| 3 | Secondary assist |
| 4 or greater, whole numbers | Strafer |

The number belongs to the target's group. In a two-player fight, P1 and P2 can each have a Chaser. Even enemies sharing a target may show the same number if one of them does not advance the counter. Studio does not sort by distance, position, appearance order or slot.

The prey lookup uses the same tick and context. It matches the object address **and** allocation cookie, and checks the UID when supplied. A UID alone can resolve a reference with no address. A null value, an unavailable field and an ambiguous or stale reference are different cases. Look for **None**, a blank or dash, or **Unresolved**. Inspect the raw `prey` cell if needed. No target carries over just because a slot number stayed the same.

**AI role** describes an assignment, not the action playing on screen. It requires a resolved player or ally, a positive whole priority, an explicit true `chases`, and a usable sample. Inactive, non-chasing, skipped and enemy-targeting cases have separate labels when detectable. A boss with insufficient assignment evidence can show **Boss · unconfirmed**. Missing fields can leave the role blank. A mod can change the meaning of these properties. Use the raw number and prey independently in that case.

### Evidence from the supplied vanilla scripts

- In MAIN frame 2, `f_SetTargets` initialises a counter per player, stores `prey` and `priority` unless `skiptarget` is set, and advances that target's counter for `chases`. `f_Prioritize` promotes an actor and adjusts others with the same prey. The rank branches in `f_EnemyWalkInit` and `f_RangedWalkInit` motivate the four descriptions above. The wording is a viewer convention.
- The level 56 Necromancer calls into ordinary walking logic through `f_DasherWalk`. Being a boss alone does not exclude standard assignments. `f_BarbarianBossWalk` can target another enemy, the bat boss can directly select a player, and the big troll can skip normal target assignment. The viewer checks the recorded evidence for each tick. It cannot recognise every custom AI routine or prove a retained number is still meaningful.
- The supplied MAIN PAK used for this analysis has SHA-256 `94f390e083bf4a188d41bd7b59030ee99e51129e192ef3ba17952b46dfc14f96`. Names refer to its local script export. No game scripts are required to open a recording.

## Timeline and inspection

- **Space** toggles play and pause. Normal playback follows recorded monotonic timestamps. **← / →** pause and move one recorded simulation tick. Hold for 180 ms for continuous stepping at the selected speed, 30 ticks per second at 1×. Release to pause. Text editing, popups and lost window focus suspend the shortcuts. The scene strip uses the slider's width and aligns its cursor with the thumb.
- Click an actor. **Follow enemy** follows one recorded ID. **Follow slot** follows successive occupants. Use **Next ID** or **Previous ID** to compare the handover. A retained value might also be a common default. No reset is inferred from the slot alone.
- Search **Display** for a name such as `wander`, `magic_timer`, `agility` or `weapon_critical`. The vanilla reference includes 791 candidate names from a static scan of 92 relevant movies, including MAIN and level scripts. It is a searchable aid and can include ambiguous names or miss dynamic ones. Other actor fields appear from the open recording only. A name present elsewhere in a recording need not exist on the selected tick. A missing value is different from zero.
- Try `examples/synthetic-attributes.cctlog`. At tick 2, E1 #17 has `mod_wave` equal to zero. At tick 3 the field has gone, HP is 67, and the role changes from Chaser to Primary assist. At tick 4, E1 #18 replaces the previous occupant. At tick 5, the drop is gone. This example is synthetic and contains no game artwork.

## Character and weapon stats

Look for `level`, `exp`, `strength`, `defense`, `agility`, `magic`, `weapon_strength`, `weapon_defense`, `weapon_agility`, `weapon_magic`, `weapon_critical`, `weapon_magic_type` and `weapon_magic_chance`. Studio shows recorded values. Scripts can also compute temporary results. MAIN's `f_UpdatePlayerAttributes` and `f_UpdatePlayerAgility` take equipment and pet effects into account. Do not add those bonuses twice.

| Reading | Interpretation |
| --- | --- |
| `weapon` | Visual selection used for the static outfit, subject to asset availability. Beefy poses hide the weapon. |
| `weapon_stats_id` and `weapon_stats_tick` | Most recent observed `f_WeaponStats(zone, num)` selection and tick for the entity. A missing call leaves these unavailable. Direct scripts can subsequently change bonuses. |
| `weapon_draw_frame` and `weapon_draw_tick` | Last selector frame observed after `f_Weapon` returned, when ownership could be resolved. It can reflect a repaint or an earlier tick. |
| `weapon_critical` | In the relevant vanilla `f_Damage` branch, a positive N is a 1 in N roll on an eligible hit. Zero disables that roll. This is not a prediction of all attacks or modded damage rules. |

In vanilla level 56, `f_SpawnEvilKnight` can select 57, 31, 35 or 57 and apply the corresponding stats. The level's `f_Spawn3` then sets `e_boss.weapon` to 57 without repeating the stats call there. This is why the synthetic example deliberately shows weapon 57 and stats ID 35. The recorded fields are independent of the picture.

## Frames, facing, size and pickups

**Facing and frames** displays the outer clip and body frame counters when available. With animation enabled Studio selects recorded poses where possible. Studio mirrors a pose about its authored pivot when a signed facing is available. It uses world-space artwork bounds, 20 twips per world unit, recorded scale and available offsets. Rotation, deformation, interpolated movement and frame-specific shape changes can still make the illustration differ from a game screenshot. Fallback portraits and markers are schematic. **World origin (0, 0)** shows a crosshair at zero or an edge indicator when zero is outside the view.

**Animal orbs** and **Item drops** have separate display filters. Enable **Character sprites** for embedded images. The default world pass looks for active `animal1` through `animal128` and `fx1` through `fx1024`. It uses a displayed `body.item` and positive numeric `item_type` to distinguish pickups. An item moving to the HUD can still qualify. Mod-specific containers or names can escape this scan. Reuse is tracked using the sampled clip, selector and observation continuity. Replacements between samples can be invisible.

The animal selectors follow MAIN's `f_CreateAnimals`, `f_PlaceAnimal` and `f_AssignAnimal`. Artwork comes from the `follow` pose in the animals movie with the `body.body` selector. The FX selectors follow `f_FX`, `f_ItemSpawn` and `f_GoldDrop`. The importer uses the FX `item` pose, including supported gem and weapon variants. Offline extraction matched 29 animal frames and 43 tested drop selections in the supplied files. Those tests establish artwork availability. A live run is needed to check registration, lifetime and scale in the game.

## Optional capture settings

For the existing plugin loader, `plugins\castle-telemetry.ini` is optional. The Windows ZIP provides a template at its top level. The DLL reads the `[telemetry]` section at game startup. Add desired keys to an existing installation and restart. The Studio display checklist is independent.

| Key | Default | Effect |
| --- | --- | --- |
| `all_attributes` | 1 | Scan the direct named ActionScript properties of observed actors, regardless of whether a name is known to Studio. Set to 0 for the smaller fixed-property path. |
| `stat_arrays` | 1 | Expand `resists`, `combo_unlocks` and `magic_unlocks` even at depth 0. |
| `attribute_depth` | 0 | Keep other objects as references. Set 1 for a level of plain object or array data, up to 4. Clip references are not recursively followed through the level. |
| `attribute_children` | 0 | Add named child properties and instance references under `@child` and `@instance`. |
| `attribute_limit` | 4096 | Limit per actor, from 16 to 4096 fields. |
| `attribute_budget_us` | 2500 | Shared target time for attribute scanning per tick, from 100 to 15000 microseconds. |
| `world_budget_us` | 750 | Additional time target for the orb and pickup pass, from 100 to 5000 microseconds. |
| `animation_frames`, `weapon_calls`, `animal_orbs`, `item_drops` | 1 each | Separate switches for clip observations, equipment calls, animals and pickups. |

Time checks are periodic. They limit work but cannot guarantee a frame time. Keep the default depth initially. More depth can increase overhead and file size substantially. For slower captures compare identical scenes with `all_attributes=0`, then try reduced budgets or depth. Check **Session** for partial samples. A partial snapshot does not prove a property was deleted. Inspect what a mod stores in its fields before sharing logs, especially with extra depth enabled. The recorder stays local.

## Native evidence and format

These addresses describe the supported executable at its preferred base only. The scanner reads memory and avoids executing ActionScript getters. It uses the existing observed update boundary and dispatch path.

- For direct properties, an object holds the table count and entries pointer at +0x04 and +0x08. Eight-byte entries contain a 16-bit name ID and a pointer at +0x04 to a 12-byte cell. Clip references include an allocation cookie from +0xe8. The supported Array getter around 0x51e99d and copy at 0x51ea3b–0x51ea8d use a 16-bit length at +0x24 and 16-byte values via +0x20.
- Built-in name registration around 0x521d3d and 0x521d61 and the MovieClip/Scene getter at 0x51bcb0 identify scale and frame access. At 0x51bd39 and 0x51bd66 the 16-bit fields at +0xf2 and +0xf4 give current and total frames. Zero current frame reads as one. The x scale path at 0x518ed0 uses a signed stored scale when valid. An unsigned matrix magnitude alone cannot establish direction. The parent lookup at 0x51be3f uses +0xc4. Weapon ownership follows the bounded parent search used by `f_GetPlayerClip`.
- The scanner stages groups of up to 70 detached rows. The background writer builds paths, interns names and emits baseline or changed fields. This adds an optional `attrs` object to an `entity` in the existing compressed recording. `count` is the sample field count, `names` declares `[id,name]` pairs, and `changes` stores `[id,status,type,bits]` with optional object and cookie or text and text status. A single-element `[id]` removes a property. `reset` starts a baseline scoped to the context and entity UID. A partial sample stands alone. Studio reconstructs only the current history when seeking. Exported original streams retain the compact representation.
- `attrs.flags` bits are 1 for a read problem, 2 for a limit, 4 for a name problem, 8 for time, 16 for the queue, 32 for missing identity, 64 for inconsistent pages and 128 for text. `tick_end.flags` adds 256 for incomplete attribute capture and 512 for incomplete world scanning. Check `attribute_partial`, `dropped_records` and `read_faults` at shutdown.

Hidden native state, computed getters, function-local temporaries, unsupported objects, values created and removed within one tick and anything outside the observed slots or budgets can be absent. The same limitations apply to vanilla and modded actors. A successful offline test cannot guarantee complete capture in a live Steam session.

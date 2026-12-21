## 0.9.7 recorded SWF code

When capture is enabled, the 0.9.7 Windows recorder sets `script_capture` to `true` and `script_scope` to `"gameplay"` in the Log’s session header. The helper reads the indexed PAK for MAIN and each loaded scene. The recorder checks the SHA-256 of the bytes read against its own fingerprint. Modified PAKs work independently of installed resource packs.

Each successful capture stores one complete, nonempty DoAction payload (tag 12) from the root timeline, with its original frame and tag ordinal. The helper skips nested sprites and DoInitAction tags. It matches exact function declarations at the top level, ignoring ASCII case. Block size and names in constant pools do not determine the choice.

| Movie | First choice | Fallbacks in order |
| --- | --- | --- |
| MAIN | `f_SetMainfp`, usually on frame 2 | `f_ChangeLevel` or `f_LoadNewLevel` at equal priority, then a unique frame 2 block |
| Level or other scene | `f_Main`, usually on frame 1 and sometimes on frame 2 in mods | `f_LobbyMain`, then `f_Init` |

If no block qualifies or several blocks tie at the highest priority, the recorder emits a `script_gap` with reason `gameplay_block_not_found`. Captured bytecode shows what the file contained. Use recorded calls for evidence of execution.

Equipment analysis can still show hints for nested sprites if Studio has a built-in table for the exact PAK digest and the recording identifies a single matching revision. These hints add no code to the Log or export. An unknown mod can lack hints for assignments outside the captured block.

Gameplay stream 1 carries two optional JSON events outside the tick sequence. Group them by `movie` (PAK stem) and `sha256` (PAK digest). For multiple recorded versions of a movie, Studio uses `stem@sha256` in the index.

- `script_archive` carries a zero-based `part`, total `parts` and lowercase hex `data`. Each chunk has 65,536 characters except the last, which may be shorter. Concatenate chunks in order. The first three 64-character fields are the SHA-256 digests of the PAK, decoded SWF and uncompressed CTACT001 archive. The remaining hex encodes one Zstandard frame with its decoded size.
- `script_gap` carries a `reason` and may have an empty digest when the source was unavailable. Missing or ambiguous PAKs, a changed digest, helper errors, timeouts and incomplete captures can leave gaps. Studio also reports invalid or incomplete archives while keeping gameplay readable.

When a Log has `script_capture` enabled, Studio checks every MAIN and scene fingerprint against the archives and gaps. If recording stops after the fingerprint but before the first archive part, Studio reports the missing revision. If another revision was captured, it stays labelled with its own digest. A single captured revision cannot supply analysis rules for both.

Capture accepts PAKs up to 32 MiB and tracks up to 512 versions. The hex envelopes, including hashes, are limited to 16 MiB per version and 64 MiB per Log. Studio accepts up to 262,144 tags and 128 MiB of decoded data per archive, with a 512 MiB total decoding budget per Log.

Recorded code takes priority over the [artwork archive](#swf-code-archive), even during a pack preview. Older Logs may need **Auto artwork** with the exact original PAKs. A digest alone cannot recover missing code. Compression and splitting retain the records. Log selections keep complete captured archives and capture gaps for MAIN and the selected scene names, including all recorded versions.

Both Demo exports remove `script_capture`, `script_archive` and `script_gap`. They preserve `script_scope` so Studio can regenerate linked artwork with the same script selection. Artwork can still contain scripts. Check permissions before sharing.

## Pack-linked code in Logs and selections

Studio 0.9.9 introduced `export-selection --link-code` for Vanilla scripts. In 1.0.0, both that option and `compress --link-code` can use installed mod and Vanilla playback packs. The latter works with or without `--max-compression`. Only Logs support these options. The recorder, ordinary selection export and compression without `--link-code` create no new script links.

The **Mod** menu controls Analysis and the base for optional linked exports. Studio stores manual choices locally by the set of recorded movie names and PAK digests. Row order and repetitions have no effect. Missing packs cannot supply a saved choice. **Auto-detect mod** clears it. **Embedded MAIN** and **Recorded only** create no new links. On the command line, `--mod` takes an exact installed label with `--link-code`. Omitting `--mod` uses automatic detection.

In automatic mode, for each revision, match the movie name and recorded PAK digest against the installed indexes. A direct match needs no inference. For an unrecognised edit, use the full recording’s source rows and archive headers before filtering a selection. The known fingerprints must identify one consistent movie index from Vanilla alone or Vanilla with one mod’s overrides. Shared files alone cannot distinguish different possible bases. If the base is missing or ambiguous, keep the complete block.

The link replaces the Zstandard frame in a supported gameplay archive. The surrounding PAK, movie and action digests still identify the recording. Verify that applying the link returns the exact target bytes. Keep the full block if the link fails verification or saves no space.

For a complete Log, compare the finished linked file with the ordinary compressed file at the same compression level. Keep the ordinary copy on a tie or if the linked file is larger. Reopen a smaller candidate, check each replacement and compare every other stream byte, including RNG and artwork. Confirm that the same script revisions and digests can be restored. Only the script envelopes can change in the logical streams. Existing links remain links under ordinary compression.

After the three digests, the optional hex payload decodes to the following fields in order.

| Bytes | Meaning |
| --- | --- |
| 4 | ASCII `CTSD` |
| 1 | Version 1 |
| 4 | Little-endian uncompressed target archive length |
| 32 | SHA-256 of the base PAK |
| 32 | SHA-256 of its uncompressed gameplay archive |
| Remaining | One Zstandard frame using the exact base archive as a dictionary, or empty for an identical block |

The base and target action archives and the decode window are each limited to 8 MiB. Resolve the base by PAK digest in the installed playback packs. Studio 0.9.9 searches only Vanilla. Validate the base action digest and target size, then verify the reconstructed target digest and tags before use. A missing or incorrect pack leaves a script gap. Gameplay stays readable. Restore the matching pack before saving a self-contained Log selection. Use Studio 1.0.0 for mod links. Studio versions before 0.9.9 cannot read linked scripts.

## 0.7.5 placement colours and transforms

The `display_tree`, `visual_tree`, `screen_tree` and `attack_tree` pages retain the 44-byte node layout. Each new page includes a hex string named `colours`. An empty string means that every node in this page uses the identity transform. An absent field means the recorder did not sample colours.

Each entry starts with the zero-based node index within this page. If bit 7 is set, the read failed and there is no payload. Otherwise eight signed little-endian 16-bit values follow. The order is red, green and blue multipliers, red, green and blue offsets, alpha multiplier and alpha offset. Unlisted nodes have multipliers of 255 and offsets of zero. Start at opaque white. For each parent and child in turn, multiply each inherited component by its multiplier divided by 255, add the offset and clamp to 0–255. Unknown colour propagates to descendants. The sample describes the simulation tick, without interpolation between rendered frames.

The display matrix is identity when the game marks the placement transform inactive. The old contents of the matrix storage do not determine its position. Measured number effects and custom dust also receive visual trees to preserve their independent child selections.

## 0.7.4 display text

A `display_text` record belongs to one context, tick, tree and zero-based node. The recorder samples the visible text field while traversing the display tree. Its `native_text` contains the field buffer as a string. The empty string means a cleared buffer, JSON null means the buffer could not be read and an absent key means no native observation. Long strings that do not fit in a sample are marked unavailable, never truncated. `numeric_text` is an additional integer view of canonical signed decimal strings. Use `native_text` to preserve leading zeroes and spacing.

A direct sample takes precedence over the ActionScript cells `text` and `ntext`. HUD and item counts require a direct reading for the visible placement. Never fill them from inventory, stats, player profiles, a different text field or a previous tick. Studio annotations use separate controls. Artwork may also include `screen_font`, with the compressed bitmap font descriptor and coverage plane.

## 0.6.14 optional fields and linked artwork

* A tick-end event can carry the original typed `insane_mode` cell from the active root. Only a successful read is emitted. A missing cell is unknown.
* With hitboxes enabled, supported dispatch records can carry `hit_state`. Its two groups use the field order in `src/hit_state.hpp` of the native source. The low ten bits describe the attacker and the rest describe the target. The `absent` mask distinguishes a missing or explicitly undefined member from an unsuccessful read. The owner and victim flags compare the object with the prospective target. A zero is a real observation. Always retain the call ID and order when interpreting multiple checks on one tick.
* The optional art stream has a length-prefixed JSON manifest followed by blobs. Shared image pages have offset u64::MAX, a pack edition, a SHA-256 digest and a length. A shared vector body has an empty data field plus a `shared_shapes` entry keyed by local symbol ID. Its tuple stores the pack edition, digest, byte count and whether to prepend the original little-endian ID. Bounds, type, local timelines, transforms and references remain in the log. Unknown shapes, unmatched assets and short payloads stay local.
* An art pack begins with the eight bytes `CCTVAN01`, a little-endian 32-bit entry count, then entries sorted by binary digest. Each entry contains a 32-byte SHA-256 and a little-endian 32-bit length. Payloads follow in that order. The viewer pins the hash of the header and index for each edition. It checks every referenced blob against its digest on use. Only the two known filenames beside Studio are accepted. A recording cannot supply a file path.
* A linked copy retains the original gameplay and RNG payloads. Re-embedding may change container compression and manifest encoding. Use the restored copy when sharing without the packs. Neither operation changes the source log.

# Capture and sharing formats, version 1

## Version 0.6.13

For a verified `f_FX("item")` checkout, the DLL keeps the outer FX object and body allocation as its identity across selector swaps. The first observation still needs a live item selector. A subsequent blank selector requires the same verified checkout, previous tick, root frame, body, cookie and type. New checkout resets this identity even on immediate slot reuse. A recorded display tree determines what is drawn. The serializer never fills a gap from another tick. Earlier recordings may assign more than one UID through landing or blinking. The item table preserves those historical IDs.

### Tick detail

The container still has gameplay, RNG and optional embedded assets. New JSON events are scoped by the existing context and simulation tick. Use the tick index for time and do not advance an unseen playhead.

* `display_tree` describes the recorded level and now supports separate external actor dictionaries. Match the entity to a unique visible branch by allocation cookie and depth. Verify the pose and stage length, then match direct child depths and symbol IDs in the source movie. The inner transform includes both off-diagonal matrix entries. A mirrored parent is already represented.
* `screen_tree` uses stage coordinates and excludes the level loader while the world is present. A movie needs a unique dictionary match. `display_text` links a tree and node index to readable `text` and `ntext` cells. Live strings win where their placement can be established. Earlier artwork can lack the runtime bitmap font. Some fields are native, obfuscated or populated without a readable property.
* `visual_tree` describes the current drop or layered FX checkout. Join by context, tick, UID, allocation cookie and depth. Each page contains up to 26 nodes in 0.7.5 or 28 in earlier captures. The root matrix remains in the parent world. The recording of a blank terminal clip takes precedence over the default sprite. Missing or broken pages do not supply playheads. `display_x` and `display_y` distinguish a moving drop from its gameplay position. Display pages have end bit 1, partial bit 2 and direct world root bit 4. Only a complete tree is eligible.
* `drop_origin` is attached to the first sampled drop by its checkout address, cookie, slot and UID. `checkout_tick` records the checkout. `callers` stores up to 12 observed enclosing dispatch names, nearest first, excluding the allocating FX call. `source_uid` may identify the first argument of a known outer routine. A value of zero means unavailable. Flags 1 and 2 report dispatch truncation and unreadable names. Recursion beyond 64 levels cannot supply a reliable chain. A call name is evidence of a path through code. It does not establish that a particular random draw selected the item. Registration can fail when a native or custom allocator bypasses this dispatch.
* `attack_tree` is keyed by the collision call ID. Geometry is sampled at the call, independently of the end-of-tick display. `hazard` holds additional measured fields. The viewer draws the explicit edges of `f_MeleeCheckHit` and the measured ranges of `f_ExplosionCheckHit`. It gates the projectile height bands, magic area, stomp and fire rules on the supplied MAIN fingerprint. The projectile and fire tests also need the corresponding movie geometry. Widths include the transformed corners of each verified shape, including rotation and skew. Missing extents stay unknown. Coincident horizontal edges give a line. Boxes show the recorded checks, with no persistent reach before or after them.
* `vm_tree`, `vm_fields`, `vm_name`, `vm_args`, `vm_set` and `vm_snapshot` are diagnostic events. The snapshot traverses reachable tables and arrays from the stage and shared roots. It visits display clips, follows object references once and reports queue and traversal issues. Setter order covers the observed setter during active simulation, including before, proposed and resulting values when readable. `vm_args` continues long argument lists after the initial 12 cells. `vm_snapshot` includes visited and queued counts, field count, setter count and issue flags.

Paranoid mode still has a 20 ms VM scan target, a maximum of 16,384 reachable objects per scan, 4,096 entries per object, 64 VM contexts, 8,192 display nodes per tree, bounded string buffers and a finite event queue. Individual capture paths also have deadlines. Slow ticks, skipped events, inaccessible cells, helper errors and incomplete pages require attention. A zero error count does not prove that every code path was observed. This cannot see arbitrary native writes, every stack temporary, every bytecode instruction, every write outside observed simulation or objects created and discarded between samples.

### SWF code archive

For recordings with `script_scope` set to `"gameplay"`, standard Auto artwork applies the [same gameplay block selection](#097-recorded-swf-code) to matching PAKs. Its archive scope is `Gameplay DoAction`. Older recordings retain the standard `DoAction + DoInitAction` scope introduced in 0.6.18. Older archive entries without a scope use the original full tag set. Before 0.9.7, raw Logs depended on a separate artwork pass for this data.

Resource packs may carry a first page beginning with CTREF001 and a JSON object. The sources map indexes lowercase PAK stems and sets of SHA-256 hashes. The mains map indexes known MAIN digests and selected function fingerprints and weapon tables. Pack page and index verification cover this metadata too. No script runs on pack discovery.

When the original session has `paranoid=true`, Auto artwork looks up available scene and actor PAKs with their recorded SHA-256 digests, observed SWF argument names, MAIN, actor bindings and matching stage candidates. The helper reads the active game data directory offline. Digest mismatches are rejected. Candidate matches are labelled and can include a stage that was available but never shown. Missing, ambiguous and unsupported movies can leave gaps. Dynamically loaded movies without any observed name or binding can be absent. This is a static archive of matching movies and cannot prove that individual scripts executed.

The optional `scripts` map in the asset manifest stores Zstandard-compressed hexadecimal blocks. Each entry records its movie, PAK and action digests, the basis for matching, byte count and tag count. `script_gaps` lists extraction errors. Log selections retain MAIN and selected scenes.

`export-code FILE -o NEW_FOLDER` checks the decoded action digests and creates `index.json` plus numbered files. Each `.ctactions` begins with ASCII `CTACT001` and one byte for the SWF version. Repeated little-endian `<HIIHI` headers give the enclosing sprite ID (0 for stage), one-based frame, one-based tag ordinal within that timeline, SWF tag code and payload length. Exactly that many original payload bytes follow each header. Full artwork archives can also include button records, ABC tags and clip-action-bearing placements.

The index lists DoAction and DoInitAction payload offsets from the start of each archive, sizes and hashes. For each identifiable gameplay block, the movie’s `gameplay_doaction` and the matching `blocks[].file` name the same single file, such as `0000-gameplay.bin`. It contains the complete original payload. When an older or full archive has no unique match, `gameplay_doaction` is `null` and Studio writes no separate binary for that movie. The numbered `.ctactions` file preserves the entire archive in either case. Studio neither executes nor decompiles the bytecode.

### Recovery and compression

An artwork copy may use CTPIX001 lossless RGBA sheets and compressed vector payloads. PNG and earlier vector forms remain readable. The helper repacks logical gameplay and RNG bytes into larger blocks. It never drops fields from those streams to save space. The raw DLL writer uses a separate low-latency compression setting.

Recover log validates the consecutive block sequence, sizes, compression and checksums. It accepts complete gameplay records up to a closed tick boundary, discards incomplete trailing RNG records and keeps artwork only if it can be validated. The new `recovery` record stores the last verified scene, context, tick and QPC, available stream lengths, interrupted tick IDs, stop evidence and source issues. If there is no verified tick, recovery fails without replacing the input. Damage in the middle stops recovery at the verified prefix. The last observable point may precede the actual crash by more than the configured flush interval.


## Studio 0.6.12

The plugin appends two properties to the existing `camera_state` dictionary, `shake` and `shake_intensity`. Their status distinguishes a missing field from a recorded zero. The original `rot` still carries the angle used for playback.

Maps use the standard `display_tree` pages with the world flag on the loaded `map` instance. The world member of `tick_end` continues to describe gameplay, so it can be null and have flag 2 on a successful map page. Use the display page completeness, map anchor and recorded viewport dimensions to determine what can be shown. See ARTWORK.md for the additional font, bitmap and shadow records.

## Studio 0.6.11

The container and RNG record sizes are unchanged. The optional session flags `intra_tick` and `damage_hp_after` announce the new gameplay fields. Within a context and simulation tick, `attribute_writes` pages contain `changes`. Each row is `[order,qpc,actor_uid,property,before,after]`. A missing cell is null. A present cell begins with the AS type and raw unsigned bits. Strings append text and resolution status. Objects append address and allocation cookie. Use the recorded type for signed integers, IEEE float bits and booleans. Do not identify an actor by pool index alone.

Pages carry up to 22 detached rows. Order is one-based across actors and pages, in observed completion order. Equal QPC readings are permitted. `tick_end.writes` counts changed assignments and `write_flags` reports capture problems. A page gap, inconsistent order or a total mismatch marks partial evidence. No pages and a recorded zero total mean no observed changes. Absence of the total indicates an older or disabled trace.

`f_Damage` entry records can carry the actual attacker's `weapon_critical`. Exit records can carry `hp_after` if the target still compares equal. Match the context, tick and call ID. For a scoped RNG return use data words 16 and 17 for the parent call, word 7 for the bound and words 5 and 6 for result type and bits. Verify the draw against the linked critical flag when available.

The optional pose map `popup_palette` stores non-default colours by context/UID. Value tiles use the recorded body step, selector `1 + abs(amount) + 1000 * critical + 2000 * palette` and discriminator 6000. Red, green and gold use palette numbers 0, 1 and 2 respectively. The UI validates the exact amount and crit flag before selecting a tile. Amounts outside 0 through 999 use the plain text fallback. Each ordinary pose key remains present for art coverage checks. Rebuilding from the matching PAKs replaces only the embedded art section.

### Stand-alone selections

The `session.selection` object gives the original context, inclusive endpoint ticks, sample count and source status. The derived stop reason is `selection_export`. Native gameplay rows retain their original sequence values, tick IDs and clock readings. A carried appearance or input mapping is tagged `selection_baseline` and has no invented native sequence number. Attribute deltas start again with a complete baseline for each observed UID. Only referenced field names are declared, at first use.

The exporter reads indexed spans in the active context. Where available, the verified MT state immediately before the first selected RNG record is stored as an unscoped checkpoint. Global state-changing draws and seeds between endpoints can remain unscoped for continuity. The RNG stream and its summary receive local sequence numbers and counts. A source warning remains a reason to inspect the original. No earlier gameplay tick is added to the excerpt. Re-exporting an excerpt uses the same rules.

The asset stream retains complete visited scene definitions and the shared sheets referenced by applicable poses and sprites. Image data is copied by hash, including masks, layer textures and button variants. The image offsets and animation indices are local to the excerpt. No new PAK access is needed to export an embedded recording.

## Studio 0.6.10

A capture can have `disk_reserve_bytes` in its session header and `low_disk_space` as its final stop reason. Anonymous appearances are used only for exactly paired samples. A zero UID never becomes a tracked life.

## Studio 0.6.9

The recording format is unchanged. In a display tree the pair of clip allocation cookie and signed depth links a level actor with the entity snapshot at the same tick. A foreign timeline invalidates shape lookup through that branch. Exact authored placement depth and symbol select mask ranges and opacity in the local PAK. Masks use a maximum of eight active levels and 128 visible vector components per target. The viewer skips targets with unavailable clip paths.

## 0.6.8 level display lists

The 0.6.8 writer replaces duplicate direct `scenery` rows with `display_tree` pages. It reads the loader only if native parent links connect it to the world. The existing CCTLOG02 streams and part format are unchanged. The session header includes `display_tree_v1` and `placement_budget_us`. The writer emits `display_tree` rows with the same context and tick as the entity snapshot. Each page has a zero-based `first` index, `flags` and `nodes`. Decode the latter as consecutive 44-byte little-endian records in lowercase hex, at most 28 nodes per page. Outer container compression applies to the stream.

| Byte offset | Type | Meaning |
| --- | --- | --- |
| 0 | u16 | Parent index plus one. Zero identifies the root. |
| 2 | u16 | Source dictionary symbol. The root uses zero. |
| 4 | i32 | Native depth within the parent. |
| 8, 10 | u16 × 2 | One-based playhead and frame count. Both zero for shapes or an unavailable timeline. |
| 12 | u16 | Raw field at native +0xb4, meaning unconfirmed. |
| 14 | u16 | Bit values 1 clip, 2 own visibility, 4 world anchor, 8 root. |
| 16 | f32 × 6 | Native a × 100, d × 100, b, c, tx, ty. Conversion to world units uses the inverse world anchor and ancestor matrices. |
| 40 | u32 | Clip allocation cookie when available. Zero for shapes. |

A sample starts at index zero, follows preorder and ends on page flag 1. Flag 2 marks a partial sample. Flag 4 means the outer stage could not be reached. Tick-end bit 1024 signals placement loss or an incomplete traversal. Inconsistent, incomplete and corrupt trees are omitted. No previous tick is copied across the gap. Each tick can be decoded directly after a seek. The maximum traversal is 8,192 visits and 48 nested levels. The soft time guard defaults to 1,100 microseconds and is checked every 16 visits. This is a configured limit, not a measured cost.

The artwork manifest adds `world.stage` to the existing `world.shapes`, `world.clips` and `world.items` tables. A symbol ID is local to the scene. Definitions use PAK placement coordinates in twips. Recorded positions are in world units. Visible leaves under a common gameplay child inherit its depth for interleaving with separately captured actors. Earlier and later stage siblings draw behind and in front of the gameplay branch respectively. The preview uses an independent, bounded playhead. The older `cycles` and `bursts` keys may be read for file compatibility. Neither drives replay.

## 0.6.7 observations

The outer container remains the same. Session booleans role_evidence, combat and scenery declare active capture groups. Entity records may add walk_priority, wander_cleared, display_depth, display_visible, display_number and display_critical. A death call may have death_state. An identity checkout may have checkout_state. Both use [wander, priority, temp_speed_x, temp_speed_y]. Call entry can include hp_before, attacker_uid and owner_uid. Call exit can have hp_after.

Each scenery event contains items in the order [name, signed local depth, x, y, frame, frame count, visible]. Raw frame numbers are one-based. The associated world field in an artwork scene carries reusable visual definitions, placements, bounds and the count of unsupported top-level placements. Missing measurements must remain unknown.

For Studio 0.6.8, see [body height and animation playback](ANIMATION.md) for the controls, frame selection and optional unnamed clip readings.

For the 0.5.0 additions, see [actor attributes, targeting rules, weapon stats, frames and pickups](ATTRIBUTES.md). The recording adds optional fields and property changes to the existing container.

All integers below are unsigned little-endian unless otherwise stated. These formats preserve the previous gameplay JSONL schema and CCTRNG01 record layout. Compression preserves the values of retained records. The marker policy below determines which auxiliary timestamps are present. Float bit patterns and typed values remain available in the logical streams.

## Additions in 0.6.6

The DLL sets `build` to `effects-inputs-2`. `impact` and `fx` share the existing FX pool with `explosion`, projectiles, drops and magic. The header includes `projectile_impacts` and `other_fx`. When the simulation holds a selector on one frame, `inner_frame` and `inner_frames` identify the measured nested clip. A direct named body takes precedence over an unambiguous unnamed child. Unknown labels can be resolved offline by the matching movie and recorded root. An effect with no direct moving child may use the root artwork alone. No ActionScript is executed by Studio.

Animation poses can include `cycles` (selector to verified free-running duration), `bursts` (optional legacy preview tiles for a matching bomb selector), `left_buttons` (already compensated for a mirrored glyph) and `rotation` (property name, pivot in world units, authored reflection). Updating an embedded recording discards obsolete animation pages and verifies that previously supported pose keys survive. Older Studio versions may reject the additional fields. Keep the source recording.

## Additions in 0.6.5

The container remains `CCTLOG01` with schema 1. The header includes `enemy_parts`, `boomerang_trails`, `explosions`, `splash_magic`, `magic_aura`, `magic_jump` and `dust`. These are capture switches. Missing optional fields indicate unavailable information.

| Role | Entity flag | What was sampled |
| --- | ---: | --- |
| `splash` | 64 | Splash and tornado FX |
| `aura` | 128 | Magic glow |
| `dust` | 256 | Steps and similar dust |
| `magic_jump` | 512 | Jump FX |
| `boomerang_trail` | 1024 | Individual fading copies with nested boomerang orientation |
| `explosion` | 2048 | Player bomb, numbered explosions and radial explosion |

Compact effects carry pose data, fast properties and an optional `fx_label`. These flags are local to the entity record. The observer checks the reported FX name where available and uses selected matching movie, body and child frame combinations for known layouts. Matching depends on a displayed effect at sample time. An empty stopped tail of the verified jump clip can be omitted. Effects skip full property scans.

`body_parts` maps direct child names to `[local_x, local_y, frame, total_frames]`. Frames are one-based. The scan supports eight unique named parts under the enemy's body, examines up to 32 siblings and skips hit guides. Ambiguity or excess children can suppress the observation. Optional `prompt_frame` and `prompt_frames` describe the buried player's nested joystick. `spin_frame` and `spin_frames` describe a second nested motion where observed.

Artwork can include `layers` on an animation pose, keyed by body frame. Each ordered layer contains a name, origin, frame count, reflection and images. Image key zero is the authored placement. Positive keys are observed frames. Empty layer names group unmoving art. The original tile remains available for fallback. Virtual sprite properties `@flag` and `@wings` are matched against decoded actor values. Use a matching Studio for these artwork additions.

`inspect` returns `context_details` for each context. The `tick` command includes `player_inputs` for active human player slots, with positive reads, held-only controls, changes and evidence availability. Studio derives these summaries from existing records.

## Capture and compact copies in 0.6.5

The `effects-inputs-1` writer records `auxiliary_ticks` and `projectiles` in the session header. With the default `auxiliary_ticks=0`, each context retains start and RNG boundary markers during name indexing, the first 32 advances and every 300th advance thereafter. A context recognised as gameplay by the loader or damage logic retains every subsequent boundary. The decision uses the current context state and never a fixed context ID. Snapshots, input, AS calls, RNG checkpoints, draws, seeds and `random(n)` records keep their original tick IDs. Statistics report `auxiliary_ticks_skipped`. Use `auxiliary_ticks=1` for full diagnostic timing.

Studio’s **Compact copy** checks the whole recording. Only consecutive non-gameplay starts in a context with a `context_without_game_world` diagnosis and no other activity in the event stream qualify. It keeps the first 32 starts, every 300th and the last. With RNG present, Studio only omits a start alongside an adjacent, scoped begin/end pair for the same context, tick and thread with equal state words, no error flags and no intervening record. It verifies source sequence continuity and RNG consistency before publishing a new file.

The `compact_copy` header lists sampled context IDs and the omitted RNG boundary count. JSON and RNG sequence numbers are consecutive again. Statistics still describe the original capture. Timestamps of retained records and gameplay values remain unchanged. The logical artwork stream is preserved. Output uses Zstandard level 6 for telemetry and level 1 for art. Physical stream order can differ. Omitted auxiliary timestamps cannot be reconstructed. Splitting and rejoining a compact file remains byte-exact.

### Projectile entities

`entity.role = "projectile"` uses bit 32 of **entity** flags, distinct from the tick-end queue warning. `slot` is the number from the shared `fxN` pool. A drop and a later shot can occupy the same slot. A change of body token, allocation cookie or effect frame, or a gap in observation, starts a new identity within that recording.

In the supplied vanilla MAIN, `f_FX` near line 15697 clears `shadow_pt`, `owner`, `hit_function`, `attack_pow` and `projectile_type` on reuse. `f_Shoot` near line 22267 assigns the owner, starting height, motion and shadow. Magic spawns around lines 14512 and 26424 can bypass `f_Shoot`. `f_RemoveShadow` near line 27658 deactivates and clears the shadow. The test requires a live shadow, a displayed body, numeric position and speeds, plus a type, hit handler or named attack with power. A live `body.item` remains a pickup. `item_type` can be stale. Artwork always uses the observed frame pair and totals.

Fast properties include `x`, `y`, textual `item_type`, `owner`, `projectile_type`, `speed_x`, `speed_y`, `speed_z`, `gravity`, `attack_pow`, `damage_type`, `h`, `bounces` and `bounces_max` where available. Dynamic fields use the existing attribute settings and time budget. The world pass reports incomplete scans with `tick_end.flags & 512`. No extra native hook is installed.

`f_ProjectileMove` near line 3276 advances `body._y` separately from ground `y`. Studio applies the actual body offset once, including when the character height display is disabled. For explicitly rotated bodies, `body_rotation` is in degrees. In the supported executable the getter at `0x51be11` passes the transform at `+0x28` to `0x5185d0`. Its explicit branch reads a float at transform `+8` only if byte `+0x26` is set. The other branch uses the matrix and a degrees conversion. The plugin omits implicit rotation.

### Artwork selection

A projectile sprite rule matches `@frame`, `@frames`, `@body_frame` and `@body_frames` on the entity. The helper finds `body` on that exact FX pose and requires both frame totals. Images are shared by hash. The helper never executes scripts. Old files without projectile observations cannot reconstruct shots.

Short body selectors of up to three frames can report `inner_frame` and `inner_frames` for a directly displayed moving `body.body` clip. A three-frame selector can also report `laser_frame` and `laser_frames`. An actor tile key packs four unsigned 16-bit fields from least to most significant in order of body step, inner step, inner total and laser step. A missing child contributes zero. Legacy keys retain their meaning. Use Studio 0.6.5 or later for the new artwork.

## CCTLOG01 (`.cctlog` and `.cctdemo`)

The 16-byte file header:

| Offset | Bytes | Meaning |
|---|---:|---|
| 0 | 8 | ASCII `CCTLOG01` |
| 8 | 4 | Version = 1 |
| 12 | 4 | Header length = 16 |

Each frame has this 32-byte header followed by its stored payload:

| Offset | Bytes | Meaning |
|---|---:|---|
| 0 | 4 | Stream: 1 = gameplay JSONL, 2 = RNG; 0 = clean terminator |
| 4 | 4 | Codec number (see below) |
| 8 | 4 | Uncompressed payload length |
| 12 | 4 | Stored payload length |
| 16 | 8 | Physical frame sequence, starting at 1 |
| 24 | 4 | IEEE CRC32 of the uncompressed bytes |
| 28 | 4 | Reserved, zero |

The DLL buffers up to 1,048,576 bytes separately for each stream and compresses at Zstandard level 2. It emits raw payloads when compression would save no space. Full buffers and the configured flush interval (500 ms by default) emit frames. Startup diagnostics flush more often. Compression, CRC and disk writes run only on the writer thread. The reader checks decoded length and CRC. Individual gameplay records remain bounded at 1 MiB.

| Codec | Encoding | Decoded limit per frame |
| --- | --- | --- |
| 0 | Raw bytes | 1 MiB |
| 1 | Zstandard | 1 MiB |
| 2 | Demo spans followed by Zstandard | 1 MiB |
| 3 | Counter columns followed by Zstandard | 8 MiB |
| 4 | Counter and drawing columns followed by Zstandard | 8 MiB |
| 5 | Grouped gameplay columns | 8 MiB |
| 6 | Adaptive grouped gameplay columns | 8 MiB |
| 7 | RNG columns followed by Zstandard | 1 MiB |
| 8 | Dense Log gameplay window | 8 MiB |
| 9 | Dense RNG window | 1 MiB |

Each nonterminal frame stores at least one byte (three for codecs 5 and 6, five for codecs 8 and 9) and at most 1 MiB plus 65,536 bytes. Decoded payloads must be nonempty. For codec 0 the lengths must match.

Reconstruct a logical stream by concatenating the decompressed payloads with its stream number, in physical frame order. Frames may split JSON lines, the RNG header, or RNG records. A parser must not assume record-aligned frames. Frames from the two streams may interleave between groups or independent frames. Physical interleaving is a buffering detail, not execution order.

The terminator is a frame with stream 0, next sequence number, and every other header field zero, with no payload or trailing bytes. It means the container writer closed. Gameplay `stopped` and RNG End records retain their separate capture-completeness meaning. A clean container can contain an intentionally disabled startup with no hooks. A truncated final frame is discarded with a warning; corrupt complete frames are rejected.

### Lossless compression and reader compatibility

Read the session header to distinguish a Log from a Demo. Both formats can use gameplay codecs 3–6 when saved with **Save compressed copy**. Only gameplay (stream 1) accepts codecs 2–6 and 8. Only RNG (stream 2) accepts codecs 7 and 9. All streams accept codecs 0 and 1. The live Log writer still uses only codecs 0 and 1, so Logs recorded during play keep their previous compatibility.

Use Studio 0.9.2 or newer to open Logs or Demos compressed with 0.9.2 through 0.9.8. The same requirement applies to Demos recorded or exported by those versions. Pack-linked artwork revision 4 adds inactive Frost King teleport poses and requires Studio 0.9.5 or newer. Revisions 1–3 reproduce the earlier artwork for verification. Use Studio 0.9.7 or newer for recorded gameplay scripts and linked artwork built with the gameplay script scope. Earlier compressed copies remain readable. Codecs 4–6 require Studio 0.9.2 or newer.

**Save compressed copy** keeps the recording type and preserves every logical stream byte for byte, including gameplay timestamps, RNG draws and embedded artwork. Read each stream in its own frame order even when RNG or artwork frames appear between gameplay groups. Physical offsets, interleaving, sequence numbers and the file hash can change. **Save as Demo** first applies the Demo field selection, then compresses the retained rows.

#### Codec 3 — counter columns

Codec 3 compresses a block with Zstandard after separating three integer columns. Bound Zstandard output by the declared decoded length. Read each column as an unsigned LEB128 byte count immediately followed by that many bytes, in the order `qpc`, `seq`, `tick`. The remaining bytes form the body. All unsigned integers use shortest-form LEB128 and fit in 64 bits.

Read the body from left to right. Copy literal bytes and replace markers 1, 2 and 3 with `,"qpc":`, `,"seq":` and `,"tick":` respectively, followed by the reconstructed unsigned decimal with no padding. Each marker consumes one value from the corresponding column. Decode that value as a ZigZag signed difference, add it to the previous value for this column modulo 2^64 and remember the result. Each column starts at zero for every block. Timestamps can go backwards. The encoder may leave any fields literal and uses an alternative codec if the original contains a reserved byte. No record alignment is required.

Reject truncated or unused columns, invalid integers, oversized expansions, unknown codecs and incorrect CRCs. Compute the length and CRC on the fully restored bytes. Codec 3 requires Studio 0.9.0 or newer.

#### Codec 4 — drawing columns

Decode Zstandard with the declared uncompressed length as the output bound. Keep the three codec 3 counter columns. Read six more columns, each preceded by its byte length in shortest-form unsigned LEB128. The rest is the text body. All integer codes and page lengths use the same unsigned LEB128 convention. Fixed-width values are little-endian.

| Column | Contents |
| --- | --- |
| Parents | One 16-bit difference per node. Sum modulo 2^16, starting at zero for each block. |
| Literal nodes | For N literals, first concatenate all N slices at offsets 2–39, then all N allocation cookies at offsets 40–43. The column length is 42 × N bytes. |
| Colours | Concatenated binary colour pages in encounter order. |
| References | One code per node. An empty column means every node is literal. |
| Masks | One 9-bit mask per referenced node, encoded as an integer. |
| Patches | One 32-bit difference for each set mask bit, in ascending bit order. |

Rebuild the 44-byte nodes in order. The parent column fixes the node count and supplies bytes 0–1 of every node. Code 1 uses the next literal and leaves the reference distance unchanged. For any other code, start with the previous distance (initially zero) and add half the code rounded down for an even code, or subtract that amount for an odd code. Code 0 reuses the distance. Copy the specified earlier node in this block. Reject distances below one or beyond the number of nodes already restored. For each set bit `i`, add its patch modulo 2^32 to the word at byte offset `4 + 4*i`. Replace the parent bytes even for a referenced node.

In the text body, byte 4 followed by a length in bytes represents `,"nodes":"…"`. Take 1–28 whole nodes from the reconstructed node stream. Byte 5 followed by a length represents `,"colours":"…"` and takes 0–1,024 bytes from the colour stream. Render each binary byte as two lowercase hex digits, including leading zeroes. Copy other bytes unchanged. Require exact consumption of all six columns and both page streams, then apply the codec 3 counter decoder. Validate the final byte length and CRC against the frame header.

The live Demo writer compares the available encodings 0 through 4 in order and keeps the earlier one on a size tie. It limits each decoded frame to 1 MiB, uses up to 64 KiB of scratch space per counter column and stores literal drawing nodes only. Studio can use references and patches when exporting a Demo or compressing a Log or Demo. A reader needs no resource packs to restore the bytes.

#### Reduced Demo timing

The **Reduced Demo** preset enables `demo=1` and `compact_timing=1`. Live capture ignores `compact_timing` in Log mode or with `paranoid=1`. **Save as Reduced Demo** and `save-demo --compact-timing` apply the same filter during export. Lossless compression never applies this filter.

The session header sets `demo_conversion.derived` to `true` and lists the affected event types in `demo_conversion.event_timing_omitted`. Only the top-level `qpc` on `visual_tree`, `screen_tree`, `display_tree`, `display_text`, `attack_tree`, `camera_state`, `player_name`, `call_enter` and `call_exit` is eligible. A clock can be omitted only after another nonzero clock was kept for that context and tick. Readers must treat missing timestamps as unknown. Call durations, tick clocks and input, sound and actor timestamps are preserved. Re-export preserves the disclosure. A regular Demo export cannot reconstruct timestamps omitted by the source.

`--max-compression` on either `compress` or `save-demo` tries stronger Zstandard compression on individual sections of codecs 5 and 6. For codec 6 it can also compress timestamps, attribute writes, drawing depths, colours and repeated text columns with the additional modes below. This pass preserves the input to compression byte for byte, including all retained timestamps.

#### Codecs 8 and 9 — maximum compression for Logs

Studio 0.9.9 can write these codecs when you use **Save with maximum compression…** on a Log. They require a compatible reader. Studio 0.9.8 and earlier cannot read them. Keep the original if a recipient needs an older version. Studio 0.9.9 reads gameplay windows from earlier compression previews and can try recompressing them. It replaces an older window only if the entire replacement window, including fragment headers, is smaller. Different versions can occur in one Log. Applying ordinary compression to an already dense Log retains the newer format.

Each consecutive frame starts with a little-endian 16-bit zero-based fragment index and a little-endian 16-bit fragment count. Every fragment has a nonempty body. Require the same codec, count and consecutive indices throughout. Concatenate the bodies, up to 64 MiB. The first byte gives the window version. Gameplay (codec 8) accepts versions 1–5. RNG (codec 9) accepts versions 1 and 2. This byte is independent of the container header version. The remaining framing integers use shortest-form unsigned LEB128.

**Field storage.** Check the special tags below first. For a stored length of `n` bytes, tag `2*n` introduces literal bytes and tag `2*n + 1` with positive `n` introduces a single XZ stream. Require compressed fields to be shorter than their decoded length. Limit the XZ decoder to 32 MiB. An empty literal field has tag 0.

**Tag 1, context coding.** Gameplay versions 2–5 allow tag `1` for fields 4, 7, 19, 22, 23, 28, 31 and 39. Versions 4 and 5 also allow it for field 6. Sum the field's transformed lengths across all groups. Require a total of 16 KiB to 8 MiB inclusive. Read a separate unsigned LEB128 stored byte count and exactly that many bytes of a binary range stream.

The [context mixer](src/container/group/dense/mix.rs) combines ten histories using integer tables and adaptive weights. Initialise it once per field. Decode each byte most significant bit first, updating the model after every bit. Stop at the expected field total and check the range terminator as described under **Binary range coding** below.

**Tag 3, shared tables.** Gameplay versions 4 and 5 allow tag `3` for fields 5, 23 and 42. Read the intermediate byte count followed by the ordinary storage tag and its payload. Decode exactly the intermediate length. Reverse the window transform before dividing the field into group slices. The result must match the directory total.

- Field 5 shares a [matrix dictionary](src/container/group/dense/matrices.rs) across the window. Read the original size, table byte length and key byte length for each group, then the count of frequent entries and total count. Each entry is 38 bytes. Positive keys index the frequent entries starting at 1. A zero consumes the next single-use entry. Rebuild each local table in first-use order, then restore the remaining bytes of each group.
- Fields 23 and 42 [transpose text streams](src/container/group/dense/subcolumns.rs). Read a count of 2–32 rows and 14 lengths per row. The payload stores the first part of every row, then the second part of every row, and so on. Concatenate the parts in row order to restore the original field.

**Tag 5, block sorting.** Gameplay versions 4 and 5 allow tag `5` for fields 3, 9 and 38. The transformed total must be at least 16 KiB and at most 48 MiB for version 4 or 64 MiB for version 5. Read the encoded byte count and exactly that many bytes. The payload starts with a primary index in `1..=total`, a 256-byte permutation in first-use order and a binary range stream.

1. Decode a positive run length and emit that many copies of the first symbol in the permutation. Unless the output has reached the directory total, decode a future rank from 1 to 255 and move that symbol from the front to the specified zero-based rank. Repeat for at most 4,194,304 runs. The [run decoder](src/container/group/dense/sorted.rs) uses separate adaptive models for lengths and ranks.
2. Require the symbols after the last run's symbol to be in ascending order. Check the range terminator.
3. Invert the [Burrows–Wheeler transform](src/container/group/dense/bwt.rs). The primary index gives the omitted end marker's zero-based position in the full last column. The marker sorts before every byte. Starting at row zero, follow the links for exactly the directory total, writing bytes in reverse order. Finish at the primary index.

**Tag 7, matrix tables.** Version 5 allows this tag on field 5. Read the stored length and a bounded payload. It contains the decoded length of the table and an ordinary XZ or literal block, then the decoded length, encoded length and block-sorted matrix references. Assign records in first-use order. Group depths and other attributes by symbol and undo the depth differences within each symbol. Code zero consumes a new rare matrix. A code above the common rank count references a previous rare occurrence by distance among rare codes only. See [matrix encoding](src/container/group/dense/matrices/split.rs).

**Tag 9, lane order.** Version 5 allows this tag on field 12 for totals of 16 KiB through 48 MiB. The stored length covers two ordinary blocks (metadata and 16-bit lane IDs), each preceded by its decoded length, then a reuse flag count and block-sorted flags. Per chunk, metadata gives the row count and one run number per distinct ID in first-use order. The first flag for each lane is zero. Reconstruct the ranks by sorting lanes by run number, decreasing number of fresh rows and first-use ID. See [lane encoding](src/container/group/dense/lanes.rs).

Storage choices are independent of the group predictor masks. Reject unexpected tags, overrun, underrun and trailing data.

**Gameplay directory.** All gameplay versions store 1–32 groups of 2–64 members. Read the group count. For each group read the member count, predictor mask and 43 pairs of lengths, each giving the original and transformed byte counts. The sum of member counts must equal the fragment count. Limit each group's original and transformed totals to 192 MiB each. Limit the entire window to 256 MiB of transformed fields. Read 43 fields, each containing the corresponding transformed bytes in group order.

Fields 0–9 hold the codec 6 directory and columns preceding text. For transposed Log text with 32 columns, field 10 holds the text header and fields 11–42 hold the length-prefixed columns. For ordinary text, mixed chunks with and without attribute writes, or the earlier 21-column layout, the writer can keep the entire codec 6 text section in field 10 and leave fields 11–42 empty. Concatenate the restored fields 10–42 in order unless version 4 bit 10 selects the mixed layout below.

Group predictor histories reset at group boundaries. All bit numbers below are zero-based positions in the group mask.

**Version 1 predictors.** Bits 4, 5, 6 and 8 compact drawing depths, matrices, colours and masks. Bits 12, 23 and 42 encode lane ranks and repeated rows. Bit 22 covers both attribute writes and snapshots (fields 22 and 39). Bits 37 and 41 reorder integer differences by decimal format. Version 1 rejects all other bits and field tag `1`.

**Version 2 predictors.** Version 2 retains the version 1 encodings and adds the following choices. Bits 43–47 qualify existing predictors. The directory still has 43 fields. Require every companion bit shown in the table and reject unknown bits.

| Added bit | Required companion bits | Decoding rule |
| --- | --- | --- |
| 1 | — | Restore the low bytes of forward QPC steps in field 1 from a group range stream. Each member supplies tag, high-part and backward-distance columns. The model uses nearby tags and repeated positions measured from both ends of a run. Require codec 6 member bit `0x01` throughout and reject simultaneous codec 6 group bit `0x02`. |
| 16 | — | Restore field 16 from one range stream for all attribute writes in the group. Use gaps, order, actor and attribute names from fields 14, 15 and 17–19. Rebuild the original clock stream separately for each chunk, preserving repeated and backward timestamps. |
| 43 | 37 and 41 | Replace both decimal reorderings with coordinate prediction. Keep the sign and decimal precision in fields 36 and 40. Decode in row order using the restored attributes in fields 38 and 39 and the property markers in field 42. |
| 44 | 23 | Read ten length-prefixed member header columns and the decoded literal length, then restore the row templates. Use the directory and restored member clocks to reinsert headers and exact timestamp differences. |
| 45 | 42 | Restore the repeated-row dictionary references before expanding row templates. Code 0 denotes a singleton, 1 consumes a miss and codes 2–65 select an entry in a 64-entry move-to-front list. |
| 46 | 5 | Reverse the matrix table and clip allocation cookie predictions before the field 5 decoder. First-use matrix keys are implicit. Cookie ranks use the preceding cookie and current symbol. |
| 47 | 8 | Reverse the mask frequency table before the field 8 decoder. Codes 1–63 give short runs of unchanged nodes, 0 introduces a longer run and codes from 64 select nonzero masks. |

Restore clocks before member headers. Restore row templates and attributes before coordinates. With bit 43, each coordinate chunk resets its histories. Code 0 repeats the previous binary32 value for that property position. Code 1 copies the corresponding snapshot attribute. Codes 2–33 select a motion prediction and a small ZigZag correction to the predicted bits. Larger codes store the ZigZag difference from the previous bit pattern plus 33. Use integer arithmetic and round ties to even to reconstruct the decimal magnitude at the recorded precision. Preserve the original sign, including negative zero.

**Version 3 predictors.** Version 3 retains the earlier predictors. Bit 7 compacts packed reference distances using the rank of the referenced node among active nodes. Restore these references before the drawing predictors. Bits 8, 9 and 50 together select interleaved motion changes and exclude bit 47. In field 9 a nonzero nine-bit mask is followed by a delta per set bit. A zero consumes one positive run length from field 8. Reject adjacent zero markers, overruns and unused bytes. Bits 9 and 50 cannot occur independently.

Bits 48 and 49 select extended row encoding for fields 23 and 42 respectively. Each requires the associated field bit and excludes its earlier option (44 or 45). The extensions remove predictable punctuation and use row structure to compress the dictionary. Reconstruct each original byte before decoding dependent coordinates.

**Version 4 predictors.** Version 4 retains the earlier choices. Each group can use any compatible combination of the following mask bits. Check the required companion bits before decoding.

| Added bits | Required companion bits | Decoding rule |
| --- | --- | --- |
| 10 | — | Split logged and ordinary chunks as described below. Keep codec 6 group bit `0x01` set and bit `0x04` clear. |
| 11 | — | Restore gaps in lane-rank order. Code 0 introduces a positive run of zero gaps, 1 introduces an exact positive byte length, and larger codes count newline boundaries plus one. Return to chronological order before measuring the gaps in the restored write payload. |
| 14, 15, 17, 20 and 21 together | 22 | Reverse sparse corrections to write positions, actor changes and value types. Use the restored gap and order streams for the write clock decoder. |
| 36 and 40 together | 43, 37 and 41 | Reconstruct sign and decimal precision alongside coordinates. Both transformed flag fields must be empty. |
| 51 | 49 and 42 | In the row dictionary, marker 65537 introduces a length-prefixed stream of attribute tails. Replace a trailing pair of bytes `127, 70` with `,"attrs":{` and the next length-prefixed tail before restoring the other row markers. |
| 52 | 1 | Replace the forward-only clock filter with the full QPC stream below. |
| 53 | 6 | Read four length-prefixed sections for member lengths and fragment sizes, a palette of 16-byte colours, gaps and keys. The remaining bytes store exact leading fragments and unfiltered members. Keys 0 and 1 restore gap codes `3*g` and `3*g+2`. Key `k >= 2` restores `3*g+1` and palette entry `k-2`. |
| 54 | 4 and 5 | Restore the group's matrix IDs before decoding literal depths. Add each depth residual to its prediction modulo 255. Copy explicit parent marker 255 and its two bytes verbatim. Preserve the sparse correction tail. |

**Mixed chunks, bit 10.** Field 10 begins with the original text byte count and a zero. Read one tag per chunk of up to eight members. A nonzero tag keeps the original chunk tag and its following `tag >> 1` bytes. A zero supplies the two decoded lengths for a logged chunk. Take the next length-prefixed item from each of fields 11–42 for that chunk only. Reconstruct the three lane columns, packed writes and entity columns in codec 6 order. Require at least one logged chunk, exact consumption of all fields and the declared text length. See [the mixed chunk decoder](src/container/group/dense/mixed.rs).

**Coordinate precision, bits 36 and 40.** Restore binary32 values as for bit 43. Copy the sign bit, including for negative zero. Begin with nine decimal places and subtract one for each power of ten from 1 through 100,000,000 that does not exceed the absolute value. Round the scaled magnitude to the nearest integer with ties to even. Remove trailing fractional zeroes and record the remaining number of places. The [coordinate encoder](src/container/group/dense/coordinates.rs) omits the two flag fields only if this reproduces every original flag.

**Clock stream, bit 52.** Read the decoded token count, a length-prefixed Zstandard frame of tokens and one binary range stream. A token `3*(n-1)+k` repeats a sequence 1–64 times. Kinds 0, 1 and 2 repeat tag 0, the pair `16, 1` and tag 16 respectively. Tokens 225–239 and 241 give a literal tag after subtracting 224. Token 255 ends the member. Reject other tokens. Use [the clock model](src/container/group/dense/tempo.rs) to decode the low byte, continuation bytes and backward distances in event order. Restore all four length-prefixed QPC columns per member and verify their total size.

For depth bit 54, predict from the last literal with the same matrix ID and preceding literal depth. If the matrix ID is new, use the symbol instead. Fall back to the last depth of that ID or symbol when the contextual predictor has no history. See [the literal depth decoder](src/container/group/dense/depth.rs) for the exact table indexing.

**Version 5 predictors.** Version 5 adds four optional extensions. Earlier readers must reject windows with an unknown version.

| Bit | Required bits | Meaning |
| --- | --- | --- |
| 55 | 16 | Restore the original event clocks first. The [write clock model](src/container/group/dense/write_clock/sync.rs) predicts page times using the chronological event stream and decodes exact residuals. |
| 56 | 36, 40 | Field 41 has 17 length-prefixed streams. Tags 34–40 select integer, history, paired axis, relative, twentieth step, mirrored and literal corrections. See [coordinate decoding](src/container/group/dense/coordinates/motion.rs). |
| 57 | 11, 48 | After restoring fields 12 and 42, use the gap row counts, chronological clock and call stack to restore call ID, parent, duration and start in field 23. Subcolumn 8 corrects the clock index for each tick start. Restore gaps last. See [header decoding](src/container/group/dense/literals.rs). |
| 58 | 52 | Keep the clock framing and use stream and binary-tree node weights. Append one more token 241 and split the token list after every 241. Store the first four positions in separate lanes, omitting missing positions. Concatenate the tails in a fifth lane before Zstandard compression. Invert the lanes using the total count of 241 and remove the final sentinel. See [clock decoding](src/container/group/dense/tempo.rs). |

For all versions, check all restored field lengths and reconstruct the codec 6 text section. Decode the codec 6 sections and verify each requested frame against its original size and CRC. See [the field decoders](src/container/group/dense/filters.rs) and [the storage decoders](src/container/group/dense/blocks.rs) for the exact layouts and model selection.

**RNG** uses 2–128 frames. Read the transformed length (at most 192 MiB) and one field. Frame lengths determine the prefix and record counts as in codec 7. Store all prefixes, then one kind byte per record. For each present kind in ascending order and each of its 31 value columns, a high-bit-first bitmap marks nonzero residuals. Unused bitmap bits must be zero. Nonzero words follow in little-endian order except for the clock column, which stores ZigZag integers by successive seven-bit planes with a continuation bit. Reassemble the codec 7 columns per frame, decode them and verify their size and CRC.

RNG version 1 uses independent codec 7 packet histories. Version 2 uses the same storage and starts fresh at each window, sharing predictions across packet boundaries. It carries the generator state, last draw, previous record per kind, sequence, tick, counters and draw ordinal. It predicts bounds and parent calls from the corrected argument and preceding draw. Every prediction carries its exact wrapping residual. Convert the shared columns back to independent codec 7 columns before reading individual packets. See [the RNG predictor](src/container/rng_columns.rs).

#### Codec 5 — grouped gameplay columns

Studio can regroup 2–64 consecutive codec 4 frames when this saves space. Each member keeps its own sequence, decoded length and CRC. A seek needs the whole group to read the columns, but only the requested member needs to expand into gameplay bytes. All predictions reset at each member.

Each stored payload starts with a zero-based member index and the member count, one byte each. Concatenate the remaining nonempty fragments in order. Reject missing, interleaved or inconsistent members. The combined bytes contain exactly eleven sections, a directory followed by ten columns. Each section starts with a little-endian 32-bit compressed byte count followed by exactly one standard Zstandard frame with a known content size.

The directory expands to at most 2,560 bytes. Read ten unsigned LEB128 integers per member, in physical order. These give the byte lengths of the member's slices in the `qpc`, `seq`, `tick`, parent, literal, colour, reference, mask, patch and text columns. The final integer is twice the text length plus a one-bit flag for field encoding. Each column concatenates its slices in member order. Require exact lengths, at most 8 MiB across a member's slices and at most 192 MiB across the group's columns. Reject any trailing bytes.

For `qpc`, each ZigZag code represents the sum of two consecutive codec 3 deltas modulo 2^64. Recover each delta by subtracting the previous recovered delta (initially zero) and encode it again as ZigZag unsigned LEB128. The other eight non-text columns use codec 4 bytes unchanged.

When the field flag is set, read the original text length as unsigned LEB128, then seven byte-length-prefixed counter columns as in codec 3, then the marked text. The encoded text slice must be smaller than the original text. Copy drawing markers 4 and 5 together with their length codes without interpreting the bytes inside those codes.

- Markers 14–20 restore `call_id`, `parent_call_id`, `duration_qpc`, `native_update_counter`, `begin_qpc`, `attribute_qpc` and `snapshot_qpc` respectively. Restore the leading comma, quoted key, colon and unsigned decimal as in codec 3.
- Markers 21 and 22 restore `"raw_bits":"0xhhhhhhhh","status":"ok","type":T,"value":`. Read the following decimal up to `}` (at most 32 bytes) and leave it verbatim. For marker 21 use type 16 and the bits of the finite IEEE binary32 value. For marker 22 use type 4 and the bits of the signed 32-bit integer. Write the bits as eight lowercase hexadecimal digits.
- Markers 23 and 24 consume two inline unsigned LEB128 values, each fitting in 32 bits. Restore `[id,1,T,raw]` using those unsigned decimal values for `id` and `raw` and type 16 or 4 respectively.
- Copy other bytes unchanged. Require the original text length and full consumption of all seven columns.

With the flag clear, use the text slice directly. Prefix each of the nine restored non-text columns with its unsigned LEB128 byte length and append the text. The result must fit the member's declared decoded length. Apply the codec 4 decoder after its Zstandard step and check the member's length and CRC.

#### Codec 6 — adaptive gameplay groups

Studio compares the compressed sizes of alternative encodings for timestamps, parents, drawing changes, colours and repeated rows. It checks that each candidate restores the exact input bytes and counts the directory and fragment headers when comparing group sizes. A Log or Demo can mix independent frames, codec 5 groups and codec 6 groups. The choice affects storage only. Every recorded row, timestamp and drawing in the input to compression survives in its original order.

**Directory and limits.** Use the codec 5 group framing and eleven sections. All members of one group must have the same codec. The codec 6 directory adds one group flag byte followed by one flag byte per member **before** the ten integers per member. Its decoded limit is 2,560 bytes plus this prefix. Reject group bits outside `0x0f`. In the member flags reject `0x08` without `0x04`, `0x20` without both `0x04` and `0x08`, and `0x40` without `0x02`.

| Group bit | Meaning | Requirement |
| --- | --- | --- |
| `0x01` | Chunked text | One item per run of up to eight members |
| `0x02` | Range-coded forward clock bytes | Every member has bit `0x01` |
| `0x04` | Transposed text columns | Group bit `0x01` is set |
| `0x08` | Drawing reference runs and reversals | Decode before using references |

| Member bit | Set | Clear |
| --- | --- | --- |
| `0x01` | Recent timestamps and steps from the peak | Codec 5 paired `qpc` deltas |
| `0x02` | Parent depths and escapes | Codec 4 parent deltas |
| `0x04` | Drawing changes grouped by literal | Codec 4 literals, masks and patches |
| `0x08` | Paired matrix words in literals and patches | Independent matrix words |
| `0x10` | Colour indices followed by their values | Interleaved codec 4 colours |
| `0x20` | Drawing changes sorted across a chunk | Member-local ordering |
| `0x40` | Depths predicted from drawing references | Use the parent format selected by `0x02` |
| `0x80` | Colours predicted from drawing references | Use the colour format selected by `0x10` |

The first nine lengths describe member slices after section decompression, restoration of any range-coded clock bytes and reversal of any chunk sorting. The last integer still gives twice the member text length plus the codec 5 field flag, measured **before** text chunking. Use these lengths for the 8 MiB member and 192 MiB group bounds. Restore parents before drawing changes. All member predictors reset at each member. For all nested columns below, read a shortest-form unsigned LEB128 byte count and then exactly that many bytes. Reject unused bytes, incomplete values and expansions beyond the declared bounds.

**Timestamps (`0x01`).** Read the tags, low bytes, high parts and backward distances from four consecutive columns in the `qpc` slice. Start with a cache of 16 zero timestamps and a peak of zero. Each tag byte yields one timestamp.

- Tags 0–15 select the corresponding zero-based cache entry. Require the first matching entry.
- Tag 16 consumes one low byte. Start with its low seven bits. If the high bit is set, add a positive unsigned LEB128 high part shifted left seven bits. Add this distance to the peak.
- Tag 17 subtracts a positive unsigned LEB128 backward distance from the peak.
- Reject other tags, new timestamps already in the cache and results outside unsigned 64-bit range.

Encode the difference from the old cache front modulo 2^64 as a codec 3 ZigZag delta. This directly restores the codec 3 column. Move the selected or new timestamp to the front, evicting the last entry on a miss. Update the peak to the largest timestamp seen.

**Binary range coding.** The forward clock bytes and certain attribute write deltas use separate streams of binary decisions. Start with the inclusive unsigned 32-bit interval `[lo,hi] = [0,0xffffffff]`. Read the first four bytes as a big-endian code. For probability `p` of a one in units of 1/65536, set `mid = lo + floor((hi-lo)*p/65536)` using a wide product. If the code is at most `mid`, decode one and set `hi = mid`. Otherwise decode zero and set `lo = mid+1`. Before the next decision and after the last one, while the top bytes of the endpoints agree, shift all three words left eight bits modulo 2^32, filling the low byte of `lo` with zero, `hi` with 255 and the code with the next input byte. Require exact consumption and a final code equal to `lo`.

**Forward clock bytes (group bit `0x02`).** The decompressed clock section must be shorter than the sum of its directory lengths. For each member, read three columns for tags, high parts and backward distances. The remaining bytes form one range stream for the group. Decode a low byte for each tag 16 in member order, most significant bit first. Insert the length-prefixed low column after the tags and check the directory length for each member before ordinary timestamp decoding.

For each low byte, use four binary trees of counts. Select the trees once per byte using only neighbouring tags in the same member and the previous low byte in the group (initially zero).

1. A single tree shared by all bytes.
2. A tree for the ordered pair of immediately preceding and following tag categories. The five categories are 16, 0, 1, 17 and other or missing.
3. A tree for the eight yes/no answers to whether the tags one to four positions before and after the current tag equal 16. Missing tags count as no.
4. A tree for that same pattern plus the number of thresholds at or below the previous low byte in `4, 10, 14, 17, 21, 28, 39, 62, 128`.

At each bit use the node addressed by the bits already decoded in this byte. All counts start at zero for the group. Start `p` at 32768 and for the four nodes in order replace it with `floor((65536*ones + w*p)/(total + w))` using weights 1, 4, 4 and 8. Decode with `max(1,p)`. Record the bit in all four nodes. When a total reaches 4096, halve both total and ones, rounding down.

**Parents (`0x02`).** Start with an empty ancestor stack, node index zero and previous parent zero. Increment the index for every byte token. Token 0 sets the parent to zero, resets the index to one and replaces the stack with `[1]`. Tokens 1–254 select the parent at that one-based stack depth. Require the entry to exist, truncate the stack to that depth and push the current index if the depth is below 254 and the index fits in 16 bits. Token 255 consumes an explicit nonzero little-endian 16-bit parent and leaves the stack unchanged. Emit each parent minus the previous parent modulo 2^16, even at a new root. The restored column must be larger than its encoded slice.

**Drawing changes (`0x04`).** Count nodes from the restored parents. Follow codec 4 references in drawing order. Each literal gets the next ordinal starting at zero, and each reference inherits the ordinal of its source. Read the first 38 bytes per literal as in codec 4. If bit 0 of byte 12 of that 38-byte slice is set, read a ZigZag 32-bit unsigned LEB128 delta from the trailing cookie stream and add it modulo 2^32 to the previous clip cookie, initially zero. Otherwise emit a zero cookie and leave the previous clip cookie unchanged. Append all reconstructed cookies as little-endian words after the 38-byte slices.

Stably sort the references by the owning literal's symbol (first two bytes, little-endian), cookie and ordinal, all ascending. In that order, read one unsigned LEB128 mask below 512 per reference and one ZigZag 32-bit unsigned LEB128 patch per set bit, lowest bit first. Return the masks and their patches to drawing order. Write patches as little-endian 32-bit words for the codec 4 decoder.

**Paired matrix words (`0x08` with `0x04`).** Work on little-endian 32-bit words with addition modulo 2^32. In each 38-byte literal slice, add the word at byte offset 14 to the word at 18, and the word at 22 to the word at 26. For each reference, first decode the ZigZag patch values. If both mask bits 3 and 4 are set, add patch 3 to patch 4. If both bits 5 and 6 are set, add patch 5 to patch 6. Bit numbers start at zero. A lone patch in either pair is unchanged.

**Split colours (`0x10`).** The slice contains one byte per index followed by all associated 16-byte values in order. There is no count prefix. Scan indices from the beginning, adding 1 to a running byte count for a set high bit or 17 for a clear high bit. Stop when the count reaches the slice length and reject an overshoot. The next byte begins the values. Emit each index followed by its next 16-byte value only when the high bit is clear. An empty slice stays empty.

**Drawing references (group bit `0x08`).** Decode the reference section before drawing chunks. It must be shorter than the total reference lengths in the directory. Read ULEB128 tokens until each member has its declared byte length, resetting the previous distance step to zero per member. For a token `4 × h + tag`, tag 0 or 1 repeats that byte `h + 1` times. Tag 2 emits the ULEB128 code `h + 1` when `h` is positive. For zero, toggle the previous step's low bit instead. Remember the emitted step, which must be at least 2. Runs leave it unchanged. Reject tag 3, runs crossing a member boundary, length mismatches and trailing bytes.

**Drawing chunks (`0x20`).** Divide the group into aligned runs of eight members and a possible shorter final run. The flag must be set for all members of a run or none. A flagged run must contain at least two members. Keep reference targets local to each member. Use its explicit reference codes and literals to identify nonempty chains of changes as for `0x04`. Each flagged member must have at least one such chain. Concatenate the member lists in member order and stably sort the chains by symbol and cookie. Preserve their internal order and break ties by member, then local literal ordinal. In this order read the chain's masks and corresponding patches from the concatenated slices of the run. Recover the member-local order and check the original mask and patch byte counts for every member before applying the member transforms.

**Predicted drawing depths and colours (member bits `0x40` and `0x80`).** For either flagged slice read a length-prefixed payload followed by at least one zero byte of padding. Reject nonzero padding. Follow codec 4 drawing references within this member. The restored slice must have the same length as the padded one.

* For depths, read one `0x02` parent token per literal, including the two extra bytes for token 255. The remaining payload is a sequence of unsigned LEB128 gaps and replacement tokens. Each gap skips that many **references**, excluding literals, before replacing the next reference. Unchanged references inherit the target token. Explicit parents (token 255) cannot be inherited. Apply the usual parent decoder to the reconstructed tokens.
* For colours, use the member text to recover page sizes from markers 4 and 5. Skip any field header, counter columns and embedded marker operands. Copy any colour data preceding the first node page directly from the payload. A node page can have at most one colour page. An absent colour page has length zero. For each correction read an unsigned LEB128 integer `3*gap + status`. Skip `gap` **nodes**, including literals, then replace the next node with status 0 (no entry), 1 (read a 16-byte value) or 2 (failed sample). Unchanged literals have no entry and unchanged references inherit their target's state. Emit each page in increasing local node order, using the node index followed by its value for status 1 or the index with bit 7 set for status 2. Check each colour page length. This directly restores the interleaved colours even if `0x10` is set.

**Text mode.** With group bit `0x01` clear, use the codec 5 text column. With it set, the final section decompresses to at most the sum of the member text lengths. Reverse any transposition described below first. Read one item per eight members and one more for any remainder. Each item starts with an unsigned LEB128 integer equal to twice its payload byte count plus a row encoding bit. A plain item is the concatenation of the members' length-prefixed text slices. For an encoded item restore that same sequence as follows.

1. Read a positive unsigned LEB128 plain byte count, optionally preceded by one or two zero bytes. The count must exceed the encoded payload size and fit within the sum of the corresponding text lengths plus four bytes per member. Read four columns for gaps, row order, lane lengths and remaining bytes. The number of leading zeroes selects the numeric columns that follow. No prefix gives eleven original columns, one zero gives sixteen predicted columns and two zeroes give eighteen predicted columns with packed attribute writes in the remaining bytes. The rest of the payload contains marked lines. Each lane groups related rows, such as updates to one actor, drawing page or function. The decoder uses the recorded lane lengths and order, so it never needs to infer the grouping from the JSON.
2. Lane lengths are unsigned LEB128 byte counts. Require 1–65,536 nonempty lanes whose combined length plus the remaining bytes fits the plain byte count. Expand the marked lines to the combined lane length using the numeric columns below and split at those lengths. When scanning markers or newlines, skip the unsigned LEB128 operand after markers 4 and 5 and both operands after 23 and 24. In predicted marked lines, restore those two operands from columns before scanning line boundaries.
3. For each unsigned LEB128 row command, read an unsigned LEB128 gap count and copy that many remaining bytes. The command shifted right one bit selects a zero-based lane. A clear low bit consumes the next line in that lane, including its newline. A set low bit repeats the last line emitted from that lane, which must exist. Append the unused tail of the remaining bytes after the final command. Require all lanes and gap counts to be exhausted.
4. Check the plain byte count and each member length against the directory. Apply each member's codec 5 field flag, rebuild the codec 4 columns and validate the fully decoded length and CRC for each member.

The original eleven numeric columns follow marker order in this table. Restore each named key with its leading comma, double quotes and colon. Marker 30 restores just byte 21 before its number.

| Markers | Keys in order | Values |
| --- | --- | --- |
| 6, 7, 8, 11, 12, 25, 26, 27 | `frame`, `inner_frame`, `body_frame`, `child_frame`, `display_depth`, `slot`, `uid`, `allocation_cookie` | Unsigned LEB128 values fitting in 32 bits, rendered as unpadded decimal |
| 28, 29, 30 | `body_offset_x`, `body_offset_y`, byte 21 | One format byte followed by a little-endian unsigned 32-bit magnitude |

For markers 28–30 the low seven bits of the format byte give the number of fractional digits (0–9). Insert a decimal point only for nonzero precision and pad with zeroes as needed. Bit 7 adds a leading minus sign even for zero. Preserve all other text bytes.

**Predicted numeric columns.** Start all histories at zero for each item. For every difference, decode an unsigned LEB128 ZigZag code fitting in 32 bits, add the signed delta to the history modulo 2^32 and replace that history with the result. Read in marked-line order before applying row commands. A repeated line consumes no additional values.

* Columns 1–8 contain differences for the first eight markers above, one history per column.
* Columns 9–14 are three pairs for markers 28, 29 and 30 respectively. Read the unchanged format byte from the first column of the pair and a magnitude difference from the second. Keep 256 histories per marker, indexed by its zero-based occurrence in this line modulo 256. Restart the occurrence counters on a line break and retain the histories.
* Columns 15 and 16 carry the operands of markers 23 and 24 in encounter order. Read an unsigned 32-bit ID from column 15, then a raw value difference from column 16 using the shared history slot indexed by ID modulo 512. Emit the original marker followed by the ID and restored value as unsigned LEB128 integers. Require exact consumption of all columns.
* Only items with two leading zeroes use columns 17 and 18. These carry the format byte and magnitude difference for marker 31, with independent histories and the same occurrence rules as markers 28–30. Restore `"status":"ok","type":16,"raw_bits":"0xXXXXXXXX","value":DECIMAL`. Render the signed decimal as above and fill `XXXXXXXX` with the eight lowercase hex digits of its finite IEEE 754 binary32 representation, rounded to nearest with ties to even. Only exact matches use this marker.

**Packed attribute writes.** For items with two leading zeroes, expand the fourth column before copying gaps. Read its original positive byte count as unsigned LEB128, optionally preceded by a zero for range-coded writes. The count must exceed the packed column size and fit the plain count minus the combined lane lengths. Read nine length-prefixed columns, then a literal tail. All integer operands use unsigned LEB128. All histories start at zero per item.

| Columns | Contents |
| --- | --- |
| 1 | Number of literal bytes before each tuple |
| 2–4 | Order, QPC and actor ID, each a ZigZag difference from its previous value modulo 2^64 |
| 5 | Up to 4,096 names in first-use order, each a byte count (1–128) followed by its bytes |
| 6 | Zero-based name IDs |
| 7 | Old and new type codes, two unsigned 32-bit integers per tuple |
| 8–9 | Old and new raw bits, each a ZigZag difference modulo 2^32 |

For each gap, copy the indicated bytes from the literal tail and emit `[order,qpc,actor,"name",[old_type,old_bits],[new_type,new_bits]]` with unpadded unsigned decimals. Predict the old bits from slot `(actor * 0x9e3779b1 + name_id) & 4095` and the new bits from the restored old bits. Replace the slot with the restored new bits. Require at least one tuple, consecutive IDs on first use, no unused names or column data and the declared size after appending the remaining literals. This keeps partial tuples and unmatched bytes intact.

**Range-coded writes.** A zero before the byte count inside the fourth column changes only write columns 3 and 9. Column 9 groups the same new-value differences stably by increasing name ID. Count occurrences in column 6 and restore encounter order before applying the differences. Column 3 is a binary range stream for unsigned QPC steps modulo 2^64. Add each step to the previous QPC. Reset all counts and the previous name ID to zero per item.

For each tuple, use context `c = 100000 + id` if its restored order is 1 and `c = 256*id + previous_id` otherwise. Remember this ID for the next tuple. Read the step's bit width `w` as up to 64 ones followed by zero, using decision IDs 0 through `w`. Width zero means step zero. Otherwise start the step at one and append bits in descending positions `i = w-2` through 0. For each such bit the decision ID is `128 + 64*min(w,32) + x`, where `x` is the step accumulated so far if below 32, or `i` otherwise.

Each decision ID `j` selects a global pair of bit counts. Select a second pair by the high 16 bits of `c*0x9e3779b1 + j*0x0ab12329` modulo 2^32. Compute `b = floor((2*ones+1)*32768/(total+1))` from the global pair and `p = floor((ones*65536+4*b)/(total+4))` from the second pair. Decode with `p` and record the bit in both pairs. Whenever a pair's total exceeds 240, halve its zero and one counts separately, rounding down.

**Transposed text (group bit `0x04`).** Read the original chunked section length as unsigned LEB128, then a single variant byte common to all items. For each item read its plain count and, only for variant 1, its unpacked write byte count. Read the following length-prefixed slices in column order, with one slice per item in each column. Even tails have length prefixes in this representation.

* Variant 0 has 21 columns. Each item uses a single zero before its plain count, four initial columns, sixteen numeric columns and the marked lines.
* Variant 1 has 32 columns. Each item uses two zeroes before its plain count. The slices give three initial columns, nine write columns, literal tail, eighteen numeric columns and marked lines. Rebuild the fourth initial column from a zero, the unpacked write count, the length-prefixed write columns and the unprefixed literal tail.

Restore the encoded item headers, including the low bit set, and remove the length prefix from each marked-line tail. Check the reconstructed section length against the original count and the group text bound.

#### Codec 7 — RNG columns

Studio 0.9.8 can move frame boundaries in a contiguous RNG stream to the ends of 128-byte records after the 64-byte header. It keeps the new boundaries only if the whole run shrinks, with verified stream bytes and the same number of frames. Each frame gets a checksum of its own decoded bytes. This requires no decoder change.

Studio 0.9.2 or newer can read this independent stream 2 frame. Decode Zstandard to exactly the declared length (128 bytes to 1 MiB). Copy the first `length % 128` bytes verbatim. The rest encodes `length / 128` whole 32-word rows, rounding down. Words are little-endian unsigned 32-bit integers indexed from zero.

Read one kind (word 8, range 1–9) per row in original order. For each kind in ascending order, read the other 31 word columns in index order. Each column has one residual per row of that kind in encounter order. Restore rows in original order by adding predictions modulo 2^32. Words 0–3 use the preceding row, regardless of kind. Other residuals use the preceding row of the same kind except as shown below. Histories, the last draw, all 624 generator words and the generator index start at zero per frame. Use the native generator described under logical stream 2. At index 625, seed with 4357 before the next twist.

| Kind | Prediction or state update using restored words |
| --- | --- |
| 1 | Set the generator index to word 12 if at most 625, otherwise zero. |
| 2 | If word 12 is below 624, use it as the starting offset into the generator state to predict up to 19 words from word 13 onwards, stopping before generator word 624. Replace those generator words with the restored values. Leave the current draw index unchanged. |
| 3 | Advance the generator once to predict word 12. Remember the restored word 12 as the last draw. |
| 4 | Seed the generator with word 12. |
| 5 | Predict word 18 as `(last_draw & word_26) % word_20`, or zero when word 20 is zero. |

Every predicted word carries a correction, including when a checkpoint or draw differs from the model. Check the frame CRC on the restored bytes.

### Logical stream 1: gameplay

The existing schema-1 JSON Lines records are unchanged except for additive session metadata and the new `camera_state` event. `container`, `compression` and `rng_stream` replace the physical RNG companion extension in the session header. See the DLL source package's `docs/LOG_FORMAT.md` for existing fields, flags, object identities and limitations.

`camera_state` has ordinary `seq/qpc/context/thread/tick/flags` fields, plus:

- `source`: `main_logical_bounds`.
- `camera_object`: observed native pointer for the script's `main` object; diagnostic, not a persistent entity ID.
- `scene_id`: reference to observed scene evidence.
- `frame_valid`: true only when the world/main objects are present, the scene is loaded, name indexing is complete, and bounds are finite with positive width and height.
- `properties`: typed values with the same status/type/raw-bits/value representation as entity properties.

| Owner | Recorded properties |
|---|---|
| `_root.main` | `camera_x`, `camera_y`, `left`, `right`, `top`, `bottom`, `scale`, `scale_mod`, `rot` |
| `_root` | `GAME_WIDTH`, `GAME_HEIGHT`, `compensated_camera_y`, `SCREEN_WIDTH`, `SCREEN_HEIGHT`, `ride_rotation`, `GAME_SCALE` |

Camera flags: 1 = missing main, 2 = missing world, 4 = scene not confirmed loaded, 8 = invalid/missing bounds, 16 = name indexing incomplete. Missing optional fields such as `ride_rotation` retain their typed missing status. They do not invalidate otherwise usable logical bounds. The viewer uses left/right/top/bottom directly, with world X rightwards and Y downwards. It never assumes a 640/848-pixel camera or fabricates bounds for an older log.

### Logical stream 2: RNG

Exactly the previous `CCTRNG01` stream: 64-byte header followed by 128-byte records. See `docs/RNG.md` in the DLL source and `src/rng.rs` in Studio. No records are removed when combining files. Checkpoints retain all 624 words. The RNG model uses the observed 69069 seed recurrence and native twist/tempering sequence, not the standard library's differently seeded MT implementation.

RNG and gameplay have separate sequences and call-ID namespaces. Correlate using context/tick, QPC, and explicit parent-AS-call fields. Unscoped RNG records remain unscoped. State reconstruction replays the RNG stream in its recorded sequence order; QPC sorting must not replace this order. Missing observations, overlaps, unknown descriptor state and alternate generators limit what can be inferred.

## CCTPART1 (`.cctpart`)

Each sharing part consists of a fixed 128-byte header and an exact contiguous slice of the `.cctlog` bytes. Compression is not repeated. Parts are transport fragments, not independently readable capture files.

| Offset | Bytes | Meaning |
|---|---:|---|
| 0 | 8 | ASCII `CCTPART1` |
| 8 | 4 | Version = 1 |
| 12 | 4 | Header length = 128 |
| 16 | 32 | SHA-256 of the complete original `.cctlog` |
| 48 | 8 | Original file length |
| 56 | 4 | Part index, zero-based |
| 60 | 4 | Total part count |
| 64 | 8 | Payload offset in original file |
| 72 | 8 | Payload length |
| 80 | 32 | SHA-256 of this payload |
| 112 | 16 | Reserved, all zero |

The configured limit includes the header. The maximum payload is `limit - 128`. The default total file limit is 20 MiB (20,971,520 bytes). Offsets must cover the entire original file exactly with no gaps/overlaps. All headers must agree on session hash, original size and count. From Studio 0.9.7, identical copies of a part count once. Studio verifies every copy and uses the selected file for its index. Conflicting copies, missing parts, incorrect payload sizes or hashes and a mismatched reconstructed hash still cause an error. Matching siblings are discovered in the selected part's folder by `.cctpart` extension and header identity. Unrelated sessions are ignored.

The viewer checks all parts before exposing a virtual seekable source. It does not concatenate them into memory. `join` creates an exact original file without overwriting an existing path. These hashes provide corruption detection only; they do not establish authenticity.

## Extending the format

Additive gameplay fields/events stay in JSON schema 1 when their semantics remain compatible; discovery adds new leaf paths to Studio's display checklist. Unknown JSON fields remain preserved through conversion/splitting/extraction. Breaking frame or RNG layouts require new versions. Unknown container codecs/streams are currently rejected, so adding a stream requires a reader update. Keep original records' status/raw representations when adding more convenient decoded views.

## CCTLOG02: embedded static assets (Studio 0.2.0)

The capture DLL continues to write CCTLOG01. Studio's artwork bundler produces a
new CCTLOG02: the 16-byte header contains `CCTLOG02`, version 2 and header length
16. The same frame headers, codecs, CRCs and end markers apply as in CCTLOG01.
Streams 1 (JSONL) and 2 (RNG) retain their exact logical bytes. Stream 3 contains
assets and uses codecs 0 and 1. Studio 0.2 introduced support for the version 2
container. Reader requirements also depend on the gameplay and RNG codecs listed above.
The part format and byte limit are unchanged and cover every byte of all streams.

Asset stream: little-endian u32 JSON length, UTF-8 manifest, then PNG blobs. Image
offsets are relative to the first blob byte, with length and SHA-256 recorded in
the manifest. Repeated images reference the same bytes. Stored manifests have no
local file paths. Manifest version is 1; its fields are specified in ARTWORK.md.
Studio 0.6.2 indexes SHA-256 and 64-bit logical PNG ranges. One image or the manifest may span compressed frames or file parts. Validation applies to the 128 MiB manifest, individual 64 MiB PNGs, geometry and the decoded working set. Previous readers may reject larger sessions. See ANIMATION.md for the optional animation tables. Exporting
original streams now additionally exports `session.assets` if present.

New gameplay events retain schema 1 and typed property values: `appearance`,
`input_mapping`, `input_state` and `key_queries`. See the DLL's ENTITY_INPUT.md
for semantics. The first two are state metadata emitted on change. Their scope is
(context, UID, metadata kind/mapping part); a value applies from its recorded tick
until superseded. Do not carry metadata across UIDs. The viewer retains original
record timestamps when presenting an inherited metadata record.

## Artwork metadata in 0.3.0

The original remains CCTLOG01. A session header field `auto_artwork` reports
whether the companion was found and enabled at startup. A writer-side
`art_source` record identifies a loaded scene with either a 64-digit hexadecimal
`sha256` for a candidate PAK or a `status` of `missing`, `unreadable` or
`ambiguous`. Records appear on changes and have no tick or sequence number.
The digest is over the complete PAK on disk. No local directory name is added.
Multiple differing digests for one scene prevent automatic selection.

The companion and the manual Auto artwork command both emit CCTLOG02.
For CCTLOG01 inputs they copy the compressed gameplay and RNG frames directly
and append stream 3 before a new terminator. The scene `source` includes
matching evidence and the selected movie symbol/frame. The optional text
report is external. All files needed to display the static view are in the
combined recording.

## Character metadata in 0.4.0

`actor_source` is an unscoped, writer-side record. The `pak` field is a
candidate stem. It has either a SHA-256 of the complete local file or the same
lookup status as a scene. The writer records up to 160 distinct candidates.
The companion enforces available fingerprints. Without a recorded digest,
a legacy match is labelled as a local name match. The header build tag is
`actor-art-1`. See ENTITY_INPUT.md for the four extra appearance fields.

The format remains CCTLOG02 with manifest version 1. Sprite properties still
match typed appearance values, with these additional selectors in Studio 0.4.

| Key | Match |
|---|---|
| `@context` and `@uid` | Exact identity fields on the appearance record |
| `@beefy` | True boolean or nonzero numeric beefy value, missing defaults to normal |
| `@no_weapon`, `@no_shield`, `@no_emblem` | No positive equipment index in the matching field |

Studio 0.3 does not understand these extra predicates. Use 0.4 or newer.
A manual upgrade from an existing level-only CCTLOG02 can recompress logical
streams 1 and 2. The decoded bytes and existing image bytes are preserved.

## Equipment evidence in 0.6.19

An `f_Damage` entry can include `attacker_stats_id` and `attacker_stats_tick`. They refer to the latest observed `f_WeaponStats` argument on the direct attacker's identity at dispatch. Do not substitute an owner's weapon or a later snapshot. `weapon_stats_id` and `weapon_stats_tick` on actor samples are the corresponding tick-end trace. `weapon_draw_frame` and `weapon_draw_tick` describe a draw selector. The raw actor property `weapon` may differ from both.

Exported sessions can carry `selection.equipment` entries with `uid`, `id` and the original assignment `tick`. Studio uses earlier entries at selection start and retains activation-tick entries only for that tick's actor sample and later observations. A recorded call in the selection takes precedence.

The `analyze` output includes `equipment.fields` and grouped `equipment.rows`. The field order applies to both `observed` and `expected`. Null means unknown. Only comparable columns can be counted as different. A complete match requires all eight. `source` labels the assignment evidence. `script_matches` lists static level assignments in the selected reference. Never infer a call from a matching constant.

The optional `stats` and `level_writes` sections in CTREF001 support new packs. For older packs Studio keys its bundled weapon tables by the fingerprint of the specific function and checks the historical crit table. Level hints are keyed by the selected profile's PAK digest. They do not authorise reuse of art, remove any captured bytes or authenticate a recording.

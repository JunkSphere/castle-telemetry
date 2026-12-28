# JSON Lines schema 1

For Studio 0.6.0, see [body height and animation playback](ANIMATION.md) for the controls, frame selection and optional unnamed clip readings.

For the 0.5.0 additions, see [actor attributes, targeting rules, weapon stats, frames and pickups](ATTRIBUTES.md). The recording adds optional fields and property changes to the existing container.

> In compact-1 these existing logical streams are stored together inside `.cctlog`. Export them with Castle Telemetry Studio to use the commands below. See [COMPACT_FORMAT.md](COMPACT_FORMAT.md) for the physical container and camera additions.

Logs are stored in `telemetry-logs` beside the running executable, independent of the DLL location. In auto-stop-1, normal game exit closes the logs automatically and STOP files are ignored. With `rng_enabled=1` (default), the matching `.rng` companion uses the binary format in RNG.md; preserve both files.

Each line is one JSON object. The first `session` record defines `qpc_frequency`; timestamps are integer `QueryPerformanceCounter` values. Divide timestamp differences by the frequency to obtain elapsed seconds. They are monotonic process/machine measurements, not UTC, video timecodes or a nominal 30 Hz clock. Since 0.9.1 the session header pairs `start_utc_ms` (UTC milliseconds since 1970-01-01) with `start_qpc`. Use the elapsed counter time from that anchor to the terminal `stopped` or `stopped_callbacks_pending` event to recover the end instant. A missing stop record has no known end. Older files can have only the UTC second, process ID and counter in the original filename, so times derived from them are approximate. File modification times are not session times. Selection exports retain the original clock anchor and include `first_qpc` and `last_qpc` in `selection` for the selected interval.

`seq` is assigned by the writer and orders the emitted records. Events from different threads can have timestamps out of file order. `context` identifies an observed VM generation. `tick` is a counter of root advancement calls observed within its `SWFNode::Update`, starting at 1 after hooks are installed. It is not a frame counter from rendering and not the count since level start. Context replacement resets the counter under a new context ID. Calls without a matching active update scope have `tick:null`.

| Event | Fields and meaning |
| --- | --- |
| session | Schema, clock frequency, supported EXE hash and capture configuration; `build`, `entry_mode` (`cc_plugins` or `dinput8_proxy`), `diagnostic_only`; rng-state-1 adds `rng_enabled`, `rng_format` and `rng_companion_extension` |
| startup | Flushed startup checkpoint: `stage`, numeric `detail` (hook RVA for `hook_create_begin`), `qpc`; indicates the last reached operation, not a crash diagnosis |
| diagnostic_complete | Successful startup-only checks; `hooks_installed:false`. No gameplay capture in this mode |
| disabled | Exact hash/read/byte-guard/install failure; no successful telemetry installation |
| hooks_installed | Module base and installation timestamp |
| context | VM address, root address, indexed-name count; addresses are diagnostic only |
| tick_begin | Root-dispatch boundary; flags bit 0 means the game world was already recognized |
| entity | `role`, 1-based `slot`, `object`, `allocation_cookie`, telemetry `uid`, named `properties` |
| tick_end | Snapshot boundary after the original node update and its children return; counts, completeness flags, missing slots, skipped calls and snapshot cost; `scene`, `scene_status`, `scene_id` and the retained secondary `location` label |
| scene_state | Changed scene evidence: `scene`, `scene_status`, `scene_id`, `location`, `reason`, world, typed level path/ID, loader flag, main/loading function references and main state; see SCENE_STATE.md |
| call_enter | `call_id`, nearest traced `parent_call_id`, receiver, dispatch name and name ID, declared argc, copied args |
| call_exit | Matching `call_id`, copied return value, inclusive duration |
| projectile_contact | Direct recipient and reaction evidence for one `f_ProjectileHit` check |
| clip_trace | Ordered observations of one actor and its child clips in a gameplay tick |
| movement_trace | Ordered per-axis movement requests and measured outcomes for one gameplay context and tick |
| rng_site | Optional `random(n)` location and receiver evidence keyed by `rng_call_id` in the binary RNG stream |
| identity | Observed pool acquisition/reinsertion and resulting UID |
| property | Optional one-time root/player/enemy property/child diagnostics; flags bit 0 means a child entry |
| diagnostic | A concrete condition, such as a root advancing outside the expected bracketing pattern |
| stats | Cumulative drops, copy faults, thread skips, context overflow, unscoped advances and file errors; RNG counters and sampled helper timings are described below |
| stopped | Capture disabled, writer drained and closed normally |
| stopped_callbacks_pending | Writer stopped after a two-second drain deadline with callbacks still active; tail incomplete |

A value is an object containing `status`, native numeric `type`, and (when readable) `raw_bits`. Numeric values use `value`; strings include `name_id`, byte-preserving JSON text and `string_status` (0 failed, 1 complete, 2 truncated to 79 bytes). Object values contain their address, cookie and UID where applicable. `undefined` uses type `2147483648` and `value:null`; it is a successfully read AS value, distinct from `status:"missing"` or `"fault"`. NaN/infinity have `value:null` with their original float bits retained. No object is dereferenced by the writer.

`f_Damage` arguments in formal order:

| Index | Name | Representation |
| --- | --- | --- |
| 0 | zone | Target object address/cookie/UID |
| 1 | damage_pow | Typed numeric input |
| 2 | damage_type | Typed category input |
| 3 | damage_flags | Typed flag input |
| 4 | recoil_x | Typed numeric input |
| 5 | recoil_y | Typed numeric input |

The supplied script returns `undefined` on early exits; an undefined return is meaningful. Input damage is not necessarily the health decrement after resistance or other script logic. The call's duration includes nested game calls and observer work. `parent_call_id` refers to the nearest recorded/selected ancestor; it is not a complete AS call stack. A dropped parent record can leave a reference without its parent event.

The first live capture also includes three-argument `f_Damage` calls. `argc` and `args` describe the arguments actually supplied; omitted formals are not fabricated. In scene-state-1, `f_ChangeLevel` is automatically selected for tracing, subject to the call budget, so its destination request and return are observable with an existing INI.

From 1.0.7 a gameplay `tick_end` in an online session can include two parallel four-element arrays, ordered P1 through P4. In `"ping_ms":[0,42,null,null],"ping_local":[true,false,false,null]`, P1 is local, P2 has a game-reported round trip of 42 ms, P3 has no valid reading yet and P4 has no identified player. A null time is missing, distinct from a numeric zero. A null locality marks an absent or ambiguous slot. Neither field is required. Read only the current tick and context. See [player ping](PLAYER_AUDIO.md#multiplayer-ping) for the sampling rules.

`scene_state` and its associated `tick_end` share `(context, scene_id)`. `scene` is the complete script-path basename without extension (or null); `scene_status` is `loading`, `loaded` or `unknown`. The older secondary `location` labels remain `map`, `level`, `loading`, `other` and `unknown`. Loading names describe the requested destination. This is not proof of a particular PAK file being open. Scene IDs are local to a context generation; zero means no associated evidence. Read SCENE_STATE.md for classification rules and mod limitations. Older captures lack these fields and cannot be relabeled reliably from missing entities alone.

## Damage, healing and potions in detailed Logs

In 1.0.8, `combat=1` adds `health_events:true` to the Log header. Each recorded gameplay return from `f_Damage` or `f_Heal` can carry a `health_event` object on `call_exit`. Use the enclosing `context`, `tick` and `call_id` to match the entry and return. The original typed HP values and arguments remain available. Sort by `seq` to see return order. A damage call may include a nested heal, so summing their HP differences can count the same change twice.

| Field | Meaning |
| --- | --- |
| `kind`, `cause` | `damage` or `heal`, followed by the observed reason or `unknown` |
| `slot`, `uid` | Player slot 1–4 when identified and the target actor's life ID |
| `source_uid`, `item_type`, `item_uid` | The attacker or source animal, pickup type and sampled pickup ID when available |
| `hp_before`, `hp_after` | Target HP at entry and return. They can be equal, including when healing at maximum HP. |
| `potions_before`, `potions_after` | Inventory on the actor. For a confirmed potion use, the first sample precedes the spend in the enclosing action. |
| `potions_used_before`, `potions_used_after` | Game-supplied usage counter if exposed on the actor or its stats |
| `observed_potion_uses` | Running count of confirmed potion heals seen by this recorder for this actor UID through this return. It starts fresh for a new life and can miss unrecorded calls. |

Missing numbers are `null`. The recorder verifies the actor life before reading the return values. It uses `attack` for damage with an identified attacker, `food` for a matching food pickup, `animal_orb` for a traced animal delivery and `other_healing` for recognised effects such as direct pet regeneration. A `manual_potion` or `automatic_potion` needs both the relevant action and a one-potion decrease for that same actor before the heal. Stock changes across ticks or level transitions never create health events. Unrecognised callers and incomplete evidence can leave the cause unknown. Existing call limits and drop reporting apply. The recorder examines up to 64 active dispatch levels. Demos and older recordings can omit the object entirely.

Troll Mod 5.1.2 and Crusades 2.1 include `potionsUsed`. The recorder preserves the values supplied by the mod, including zero and an unchanged counter. The counter may include earlier levels or uses that predate recording. A vanilla Log can still report confirmed uses in `observed_potion_uses` even when the two game counter fields are `null`.

## Ordered button checks in detailed Logs

With `ordered_inputs=1`, the 1.0.8 session header includes `ordered_inputs:true` and `input_query_limit:128`. Each gameplay `key_queries` record carries a `query_trace` array. Its entries inherit the enclosing `context` and `tick`. For example, these two entries show the same button returning different results in one tick.

```json
[
  {"ordinal":1,"code":8,"returned":true,"slot":1,"uid":11},
  {"ordinal":2,"code":8,"returned":false,"slot":1,"uid":11}
]
```

`ordinal` counts returns from 1 within that tick. A missing binding code or result is `null`, distinct from `false`. `slot` and `uid` appear together only for a unique active player binding with a known actor identity. They describe the binding when queried, which can change during a remap. They do not identify the script that asked.

`trace_truncated` and `trace_omitted` report whether and how many checks exceeded the limit. The existing `query_count`, `unrepresented_queries`, `returned_true` and `returned_false` still cover the full tick. Begin and end snapshots are unchanged. The trace is absent in older recordings, Demos and Logs using the default setting. Its absence gives no information about order.

## Projectile contacts in detailed Logs

With `hitboxes=1` and `projectile_contacts=1`, recorder 1.0.10 adds `projectile_contacts:true` and `projectile_contact_limit:16` to the session header. Match each row to the `f_ProjectileHit` entry using the same Log, context, tick and `parent_call_id` equal to its `call_id`. Read the Boolean return independently from `call_exit`. For example, a boomerang might produce this contact.

```json
{"event":"projectile_contact","context":2,"tick":45,"parent_call_id":27,"ordinal":1,"projectile_uid":76,"target_uid":12,"projectile_x":100,"projectile_y":128,"projectile_body_y":-7,"projectile_h":6,"target_x":101,"target_y":128,"target_body_y":0,"target_h":25,"target_w":8,"target_zone_x":99,"result":"stun","evidence":"victim+gotoAndStop:stun"}
```

The projectile position comes from check entry. Its body offset uses the displayed body when available. Target fields come from the observed recipient at contact. X and Y are world coordinates. Body Y remains separate from lane Y. Width uses the target zone’s `w` or the actor’s `w` when available. Unavailable measurements and unverified UIDs are `null`. The projectile UID follows the pooled entity life, which can end before the next snapshot. Use the call ID to distinguish checks of the same projectile. Match the flight to an entity by `projectile_uid`. The generic object UID in `call_enter.args[0]` can differ from that flight UID.

- `contact` records a verified write of the actor to this projectile’s `victim` field inside the check.
- `blocked` records the direct actor receiver of a `blocked` or `block1` animation after the check cleared the victim.
- `stun` and `damage_call` require the same victim in the immediately following `hit_function` on that projectile. The first records a direct stun animation request and the second a direct damage dispatch. Neither implies an HP decrease. Because this evidence may arrive after the original return, match by call ID and ordinal regardless of row adjacency.
- `unknown` with ordinal zero and a null target means no direct recipient was established. A true return, proximity and same-tick HP changes alone never supply a recipient.

Ordinals begin at one within each check. The last retained contact reports `trace_omitted` when more than 16 recipients were observed. The regular call budget, 64-level dispatch limit and queue limits apply. Missing rows in older Logs, Demos or incomplete traces give no evidence about whether the shot hit.

## Clip order in detailed Logs

From 1.1.2, select one player slot with `clip_player` or one enemy slot with
`clip_enemy`. Slots start at 1 and must fit the corresponding actor limit.
Both default to 0, including in paranoid mode. Demo recording ignores them.
For example, `clip_player=1`, `clip_enemy=0` and `intra_tick=1` follow P1
and link changes to tracked actor properties. Use a short capture because
this adds work to the game thread and increases the file size.

The session header includes both selectors and `clip_limit`. From 1.1.3, a value of
0 means the buffer grows on demand. Each gameplay context reuses its
allocated capacity across ticks. A positive value gives the fixed
per-tick limit used by earlier recorders (128). Readers should use
`total` to determine how many observations to expect for each tick.

Each `clip_trace` page carries the selected actor's `uid`, a zero-based
`first` offset and up to 12 entries in `clips`. Group pages by context and
tick. Check for contiguous offsets through `total`, the number of retained
observations. The recorder also emits a page when `total` is zero.

`trace_omitted` counts observations the recorder could not retain. Like
`total`, it applies to the whole tick and repeats on each page. Count it
once per context and tick. If allocation fails or the buffer size or
boundary counter would exceed its range, the recorder sets flag 128.
It keeps earlier observations and counts further omissions for the rest
of the tick. The omission count stops at the maximum unsigned 32-bit
value. Earlier recorders used the same flag for omissions after the
fixed buffer filled.

Check page offsets and `dropped_records` separately, even when
`trace_omitted` is zero. Flag 256 can appear only on a page sent after
a queue failure. If the last page fails to queue, no later page in the
tick can report it.

The first tick after actor creation can lack an established UID. The
recorder checks the slot at tick start against the previous snapshot and
stops following a changed life.

An actor loaded from a separate movie can have a different owner from
the gameplay VM. The recorder checks the selected actor's movie link
throughout the tick. Child observations require the same movie owner and
a parent chain back to the actor. A child loaded from another movie can
therefore be absent. If the actor's link reads as null, only observations
on the verified actor itself are eligible. A failed read or a link change
stops tracking. Stack samples always use the active gameplay VM.

Sort boundaries by `begin` and `end` within the tick. Both share one
counter starting at 1. A point observation has equal boundaries. A zero
end means an unfinished observation. `scope` gives the enclosing retained
observation's begin number, or 0. A nonzero `call` links to a call ID when
available. Each entry has one observed source.

| Source | Evidence |
| --- | --- |
| `advance` | Entry to the native clip advance and its return |
| `receiver` | Method dispatch on this clip, with the intern key and resolved method name when available |
| `argument0` | The clip was the first argument of a method on a different receiver |
| `write` | A changed actor property with its intern key and `write_order` in the same tick's attribute writes |

Use `clip` (address), `cookie` (life), `parent`, signed `depth` and `symbol`
to distinguish replacements, including at a reused depth. The raw playhead
values at entry are `frame` and `actor_frame`. They preserve zero.
`after` and `actor_after` are null when the original clip can no longer be
verified. A difference bounds a frame change to that interval. Nested
intervals can contain the same change. Where available at a dispatch or
write, `vm_scope` samples a verified clip in the selected tree from the VM
scope stack and `vm_function` identifies the function object by address.
These are context samples. No action bytes or argument payloads are copied.

Coverage is always `partial`. A named `onEnterFrame` dispatch is visible
when it uses the observed method path. An advance alone cannot establish
whether an anonymous timeline action ran. The observer cannot identify
every skipped handler, an action executed entirely between samples, or a
change reversed before the next sample. A write in a nested scope gives
its observed order without proving which anonymous action caused it.

| Flag | Meaning |
| ---: | --- |
| 1 | Slot unavailable, invalid, conflicting or missing a previous actor snapshot |
| 2 | A required read failed |
| 4 | Actor life changed |
| 8 | Clip identity or ancestry could no longer be verified on return |
| 16 | Parent traversal exceeded 12 links |
| 32 | Unpaired boundaries |
| 64 | Method name unavailable |
| 128 | Observations omitted due to a storage or count limit (see `trace_omitted`) |
| 256 | An earlier page failed to queue |
| 512 | Selected movie owner link null, invalid or changed |
| 1024 | A sampled object no longer has a clip type |

Earlier builds grouped owner and type failures with read failures. In
those Logs, flags 3 with an empty page and UID 0 cannot distinguish
these causes.

## Movement requests in detailed Logs

With `movement_trace=1`, a 1.0.9 Log includes `movement_trace:true` and `movement_limit:32` in the session header. A gameplay tick with observed requests produces one `movement_trace` event. Each row in `moves` inherits its `context` and `tick`. The example shows a diagonal step where the actor moves two units horizontally but only half a unit towards the upper edge.

```json
{
  "event":"movement_trace","context":2,"tick":11,
  "moves":[
    {"ordinal":1,"uid":1,"axis":"x","start_x":100,"start_y":-30.5,"dx":2,"dy":0,"end_x":102,"end_y":-30.5,"body_y_before":-5,"body_y_after":-5,"returned":true,"cause":"unknown"},
    {"ordinal":2,"uid":1,"axis":"y","start_x":102,"start_y":-30.5,"dx":0,"dy":-2,"end_x":102,"end_y":-31,"body_y_before":-5,"body_y_after":-5,"returned":true,"cause":"unknown"}
  ],
  "trace_truncated":false,"trace_omitted":0
}
```

- `ordinal` counts entries to `f_MoveCharH` (X) and `f_MoveCharV` (Y) from 1 in dispatch order. The event timestamp marks publication. A nested request has a `parent_ordinal` pointing to the enclosing move. The parent's result already includes changes made by its children.
- `dx` and `dy` preserve the speed argument on the requested axis, with zero on the other axis. Compare the actor's stored world `x` and lane `y` at entry and return to see the actual displacement. Unchanged positions are retained. The separate `body_y` fields preserve the script's vertical offsets. `returned` is the script's Boolean result. It cannot measure how far the actor moved.
- `uid` requires a recently sampled active actor or a newly observed actor life. The recorder rechecks the active state, allocation cookie and UID before accepting a result. Unknown identities, missing numbers and unavailable returns are `null`.
- Optional `hit_wall`, `on_screen`, `within_safe_screen` (X) and `y_diff_max` (Y) preserve direct, axis-matched Boolean checks. `cause` is `wall` when the same actor's wall check returns true and the move returns false. Otherwise it stays `unknown`. A screen test alone cannot establish that the camera limited a step.
- Optional `bsp_hit_index` records a single unambiguous nonnegative index returned by `f_BSPCheckLastHitIndex` under the matching actor's `f_PlainMCH` or `f_PlainMCV` handler. The game can test more than one edge during a move. A reported index identifies a tested edge without proving which edge limited the result.

The first 32 requests per tick and context fit in one page. `trace_omitted` counts requests beyond that limit or deeper than 64 observed dispatches. `trace_truncated` indicates a nonzero count. Check `dropped_records` for missing pages. The trace has a separate budget from `call_enter` and works with ordered property changes disabled. Direct assignments, differently named mod functions and calls outside gameplay updates can bypass it. Demos and older recordings omit it.

## Completeness flags

`tick_end.flags` is a bitmask:

| Value | Meaning |
| --- | --- |
| 1 | Interned name indexing still catching up |
| 2 | Configured world path unavailable |
| 4 | `total_enemies` absent/unreadable/non-numeric |
| 8 | Enemy count exceeds configured cap |
| 16 | Snapshot budget reached; remaining slots not sampled |
| 32 | Entity record could not be queued (or object not readable) |
| 64 | More than one root advance within the same node wrapper; only final state was sampled |
| 128 | Root, native incarnation or name table changed during the update; no entity snapshot taken |

`entity.flags`: bit 0 player (otherwise enemy), bit 1 identity cache exhausted. Missing `p2`–`p4` in a solo session is normal and contributes to `missing_slots`; it does not imply active-player loss. Inactive `eN` entries remain logged, deliberately exposing persisted values.

`call_enter.flags`: bit 0 no matched simulation scope, bit 1 args truncated to the first 12. `call_exit.flags` bit 0 has the same scope meaning. The default cap is 128 selected entries per tick per context; exits for accepted entries remain paired when possible. Calls before a tick share the initial budget until the first observed advance. Every full queue/CAS-contention failure increments `dropped_records`; records are never silently represented as complete. Normal exit now requests a final drain and waits up to three seconds for the worker. Abrupt termination or an expired exit wait can lose queued/buffered records or leave a partial record; the routine flush interval is 250 ms, not a guarantee on lost-data duration.

auto-stop-1 session records add `shutdown_mode:"normal_process_exit"` and `exit_wait_ms:3000`. Final stats (`stopped` or `stopped_callbacks_pending`) add `stop_reason` (`normal_process_exit`, `file_error`, or `stop_requested`). `process_exit_code` is present when the native exit hook ran. `stopped_callbacks_pending` means the existing two-second callback drain limit expired; the RNG End is then marked incomplete. A normal-exit reason describes how stopping was requested, not proof of absence of earlier drops/errors. Schema 1 and RNG format CCTRNG01 are unchanged.

## Identifier interpretation

Use `(session file, context, uid)` for analysis. Raw addresses and `eN` slots are reusable. `allocation_cookie` is the native MovieClip incarnation counter at `+0xe8`; it changes on native allocation, not necessarily on script pool reuse. Telemetry UIDs additionally change after observed `f_NewEnemy` returns and inactive-to-active transitions. `f_InsertEnemy` verifies the resulting slot and avoids double-counting a preceding pool acquisition. New allocations observed through argument capture can consume UIDs before first entity sampling; gaps are normal.

This scheme is provisional for modified scripts: aliases, renamed spawn functions and an entire deactivate/reactivate cycle between snapshots can escape its lifecycle hooks. The identity cache holds 2,048 distinct pointers per context and does not evict historical entries. Exhaustion emits UID 0 with the entity flag; the validator does not accept that as a valid enemy ID. Context capacity is 64; additional contexts are skipped and counted.

## Random call sites in detailed Logs

With `rng_enabled=1` and `rng_sites=1`, a 1.0.9 Log includes `rng_sites:true` in the session header. Each entry to the profiled ActionRandom handler queues a gameplay `rng_site` row, including calls with a bound of one or an undefined argument. Join `rng_call_id` to `call_id` on the same recording's binary **RandomN** record (kind 5). Use the RNG sequence for stream order. A gameplay `call_enter` ID, checkpoint ID or timestamp can match by coincidence. The call's arguments, result, parent and draw count remain in the [original RNG stream](RNG.md#binary-format-cctrng01-version-1).

| Field | Meaning |
| --- | --- |
| `function` | Dispatch name when the current receiver's method table entry matches the active function pointer. This works independently of the selected call budget. Aliases, missing names and dispatch nesting beyond 64 levels can leave it null. |
| `code_hash` | 16 lowercase hexadecimal digits of FNV-1a 64 over the readable function bytecode. Compare this fingerprint and the offset across recordings of the same scripts. Identical function bodies and hash collisions are possible. |
| `offset`, `offset_source` | Zero-based byte position of ActionRandom in that function. `cursor_candidate` means that an address in the interpreter's opcode data matched the start or end of exactly one decoded ActionRandom. `only_random` means that a confirmed direct method contained just one such instruction. Missing or ambiguous locations are null. |
| `attribution`, `uid` | `actor` carries the receiver's identity. `global` means the current root Scene received the call. `unknown` means that the receiver could not be attributed. Only actors have a non-null UID. |
| `actor_args` | Since 1.0.10, an optional list of verified actors passed to the current method. Each entry has a zero-based `index` (0–7) and a nonzero `uid`. Entries follow argument order and leave the receiver fields unchanged. |

The recorder checks both VM links of the script state, the context generation and the receiver's allocation cookie. An actor needs a known active identity observed this tick or the preceding tick and an active property at the call. A global function can take an actor as an argument. Its receiver remains global. Unscoped calls use `tick:null` and unknown attribution. The location can still be available independently.

For example, a global helper with actors in its first and third slots can have `"attribution":"global","uid":null,"actor_args":[{"index":0,"uid":51},{"index":2,"uid":52}]`. The recorder snapshots up to eight argument slots at dispatch entry, before reuse of the temporary values. At ActionRandom it verifies the top dispatch, receiver, function and tick, then rechecks each actor’s clip type, allocation, active state and UID. Since 1.1.0, an argument can belong to another loaded movie as long as the current gameplay context has already identified that actor. It never borrows arguments from the nearest traced parent. The field is absent if no actor can be verified. A missing entry does not rule out an actor argument.

### RNG argument diagnostics

Recorder 1.1.0 adds `actor_arg_status` to the optional `rng_site` event. It describes the argument check independently of the receiver and the script offset. Older Logs have no diagnostic fields.

| Status | Meaning |
| --- | --- |
| `verified` | All captured actor identities passed the second check. |
| `partial` | Some captured actors passed and some failed. Only verified slots appear. |
| `no_args` / `no_actor` | No arguments, or no object candidates in the sampled slots. |
| `snapshot_rejected` | Object candidates existed, but no active actor could be verified at entry. |
| `snapshot_missing` | No matching entry sample was available for this tick, including when the call reported arguments but none of the sampled slots could be read. |
| `dispatch_mismatch` | No matching direct named dispatch was established. |
| `depth_mismatch` | Neither the interpreter frame nor the depth transition could confirm this invocation. Inspect `actor_arg_entry_depth` and `actor_arg_site_depth`. A null depth was unavailable or outside the 32-slot stack. |
| `actor_changed` | None of the captured identities could be verified again at the roll. |

For matched calls, `actor_arg_count` is the argument count. `actor_arg_candidates` and `actor_arg_snapshots` are bit masks over the first eight slots. Bit zero represents the first slot. For example, a mask of 5 covers slots 0 and 2. Candidates are object references. Snapshots are the subset confirmed as active actors at entry. Read `actor_args` for the final list of verified UIDs.

`actor_arg_proof` is `frame` when the saved script state, method ID, count and argument vector match the current dispatch. The recorder compares the vector address without rereading mutable argument values. The fallback `depth` requires the active function stack to be exactly one level deeper than at entry. Both methods require the current receiver and active function to match. Neither exports VM pointers in these fields.

### Script offsets

The offset check skips immediate operands and declines malformed or nested function, With and Try bodies. Cursor availability needs a live recording check. The fingerprint and offset are unavailable when the active function is unreadable. The lookup rows use the bounded gameplay queue, so check `dropped_records` as well as `rng_dropped`. Missing rows in older Logs, Demos, disabled traces or incomplete captures give no attribution.

## RNG counters

`stats` adds `rng_records`, `rng_draws`, `rng_random_calls`, `rng_reseeds`, `rng_dropped`, `rng_read_faults`, `rng_overlaps`, `rng_descriptor_mismatches` and `rng_file_errors`. The independent binary sequence identifies RNG loss; RNG events are not expanded into JSON on the game thread. When RNG is disabled the counters remain zero and no companion is created.

`rng_profile_samples`, `rng_profile_qpc`, and `rng_profile_max_qpc` describe 1-in-256 samples of MT-draw and RandomN observer helpers. Divide QPC by the session frequency for elapsed time. These counters exclude original RNG work, hook wrapper/FP-save cost, periodic checkpoints and writer cost; they are not total overhead. See RNG.md for complete record fields, conversion rules and validation limits.

In rng-state-2, `rng_initialization_observations` counts informational reads while the verified initial seed runs before descriptor publication. It is not a drop/fault counter. RNG End data word 11 carries the same count; flag 512 marks the associated seed/checkpoints. Historical rng-state-1 files retain their original mismatch counter and incomplete marker; see RNG_LIVE_CAPTURE.md.

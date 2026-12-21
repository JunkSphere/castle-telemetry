# Entity and input capture in Studio 0.7

For Studio 0.6.0, see [body height and animation playback](ANIMATION.md) for the controls, frame selection and optional unnamed clip readings.

For the 0.5.0 additions, see [actor attributes, targeting rules, weapon stats, frames and pickups](ATTRIBUTES.md). The recording adds optional fields and property changes to the existing container.

This release adds read-only gameplay input snapshots, observed Key.isDown results,
NPC allies and appearance identifiers. The source tree includes synthetic examples. Windows essentials include resource packs.
The helper embeds matching sprites and animation sheets after normal exit.

Studio 0.6.0 ships the `actor-motion-1` plugin with the same input capture and startup fix as 0.2.1. The 0.2.0
plugin could not finish its runtime profile check, so its startup-only
recordings contain no entity or input observations.

## Confirmed native evidence

Addresses below are preferred-base VAs for the supplied EXE SHA-256
`c3c9e0aa7a59dc390841c80c63f894719a8618d6ac4cd786ea84c148eac2f75e`.
The implementation uses RVAs, not fixed load addresses. These findings do not
assert layouts for other executable builds.

| Evidence | Observed behavior |
|---|---|
| Name registration at 0x521851 | Registers `isDown` as native name ID 8. |
| Key RTTI and vtable 0x5cf3ac, slot 5 | Points to 0x524cf0. This is the Key call dispatcher. |
| 0x524cf0–0x524d51 | Checks name ID 8, reads first argument through `RawValue**`, converts with 0x515e50, calls `(*vm)->vtable[3](code)`, writes a Bool RawValue to the supplied result buffer. Returns with `ret 0x18`. |
| Provider 0x507860 | Reads provider+0x878 and tail-calls 0x50bc00. Supported provider vtable is 0x5ce844. |
| 0x50bc00 and its jump/index tables | Dispatches virtual input codes 1–150 across four PlayerContexts spaced 0x278 bytes apart. Eight routes per port use movement/axis helpers; other supported routes use bound button records. Unhandled/special routes remain unknown in snapshots. |
| 0x50b560; 0x507720 | Button lookup uses a tree at context+0x14. Node offsets: left 0, parent 4, right 8, nil byte 0x0d, code 0x10, binding pointer 0x14. Down is binding bytes +12 and +14 both having bit 0 set. The game's lookup can insert missing entries: the observer explicitly does not call it. |
| 0x50b210–0x50b4f0 | Axis, gate/deadzone and digital direction fallback readers. Read-only equivalents are in `inputs.hpp`. |
| 0x50b710 | Selects/rebinds a FlashPad; this can modify game-owned bindings. The observer does not call it. The Key hook only observes calls the game already made. |

The six added guarded regions cover 1,972 bytes; the full profile now has 28
regions and 3,568 guarded bytes. All guards and the on-disk EXE hash must pass.
The normal installation now has eight detours: three existing gameplay, three RNG,
one Key dispatcher and one normal-process-exit hook. Input observations preserve
original arguments/results and the observer's floating-point/LastError contract.

`tools/emulate_inputs.py` compares the C++ read-only reader against actual x86
input dispatch/helper instructions on synthetic bindings, including four ports,
axis thresholds, disabled axes, digital fallback and input gating. It performs
2,112 comparisons. Only the potentially mutating rebind helper is replaced by a
fixture selector. This is not evidence of live online behavior.

The compiled Key hook is also exercised by `emulate_rng_hooks.py`, using the
original argument converter/result writer and synthetic true/false device
answers at both executable bases. The test checks the result buffer, recorded
query bits, stack, nonvolatile registers and LastError.

## Script evidence and actor coverage

The supplied MAIN frame-2 script `f_CreatePlayers` creates p1 through p10.
The player initialization branch sets `npc=true` for slots beyond the four human
players; NPC logic refers to `playerArrayOb["p_pt" + i]`. Capture now enumerates at
least p1–p10 under the configured world path. `max_players` can raise this to 16;
old INIs containing 4 are raised to 10. Human players retain role `player`; p5+
or player-family objects marked npc get role `ally`. Enemies retain role `enemy`.
A mod's arbitrarily named companions outside these families are not automatically
identified. Enemy caps, snapshot budget and existing capture flags still apply.

`tick_end.players` counts player-family objects, including allies and inactive
allocated slots; it is not a count of human participants.

The new `appearance` event retains typed values for:
`p_type, e_type, helmet, shield, charcolor, emblem, weapon, npc, human, port,
player_num, beefy, instance_name, boss_meter, spawn_family, boss`. Missing
properties retain their status. The final four fields are new in 0.4.0.
`instance_name` reads the same 16-bit clip name at +0xb2 used for child
lookup. `spawn_family` is the first string argument of a successful
`f_NewEnemy` associated with the returned UID. It resets with that life.
`boss_meter` compares the actor to the current `healthmeter.u_boss` when
readable. `boss` is a separate script property with its original type.
Only boolean true is used as a flag. These indicators do not cover every mod.

A positioned health-meter target outside the enumerated slots may produce an
extra enemy sample with slot 0, provided time remains in the snapshot budget.
Slot 0 is reserved for this observer case. It does not identify an e0 alias.
The normal slot remains in use for any target already seen. The sample count
includes extra targets. Meter-only capture still needs live confirmation.

 MAIN uses PLAYER/PLAYER_NEW for human enemies as well as
players; special enemies can load other assets.

Appearance and input mappings are read each snapshot but written only when they
change. The bounded writer-thread cache avoids compression/JSON work for repeated
metadata. It compares serialized fields and ignores C++ padding. It never reads live game memory. A cache reset can repeat metadata
without changing meaning. Studio finds the last metadata for the same context,
UID and mapping part at or before a selected tick. Scrubbing backwards cannot
borrow appearance from a later tick or a different enemy lifetime.

## Viewing buttons on each tick

**Display → Readouts → Player inputs** shows a row above Positions by default. Studio remembers if you turn it off. **Inputs** shows positive checks for each active player in slots 1 through 4. Studio joins the controls by actor ID and slot and shows action names such as **Light attack** and **Use item**. A button is listed once per code even when several actions share that binding. The raw view retains the mapping and query evidence.

**Held but unchecked** means a button was down at a snapshot boundary but no check of that code was recorded. If query records are missing the summary can show **Held**. **Input unavailable** and **No confirmed input** signal absent or incomplete evidence. **No input** means no mapped check was positive and there was no recorded unchecked hold. The earlier **No buttons read** label is now **Held but unchecked** followed by the button names. A negative check of another code does not rule out this label. A positive check can repeat each tick. The game can check a button and still reject an action. Shared codes cannot identify the caller, and the local game may omit remote input.

## Input records and interpretation

| Record | Meaning |
|---|---|
| `input_state`, phase `begin` | Read-only virtual-key state immediately before the observed root advance. `known_codes` explicitly separates readable states from unavailable ones; `down_codes` is its held subset. |
| `input_state`, phase `end` | Same reader after the enclosing native node update. |
| `key_queries` | Aggregate of actual Key.isDown returns during this scoped tick. `returned_true` and `returned_false` can both contain a code. `query_count` counts observed calls; `unrepresented_queries` reports unreadable/unsupported argument codes. |
| `input_mapping` | Typed script button-code assignments for p1–p4, in two parts of ten properties. Player slot is not assumed to equal controller port. |
| `appearance.port` | The player's recorded script port assignment. |

The twenty mapped actions are start, accept, back, select, left, up, right, down,
walk_left, walk_up, walk_right, walk_down, punch1, punch2, jump, projectile, shield,
magic, l2 and r2. Mappings come from each player object, so modified scripts can
change them. The Inputs inspector combines mapping records with snapshots and
query observations; null means unknown, not released. Several actions may share
one input code.

Snapshots cover the 88 routes implemented by the guarded native dispatcher.
The other 62 codes are not synthesized, even where the original routine normally
returns false. Actual observed queries for codes 1–150 still appear in query
sets. Arguments outside that range or unsupported conversion forms increment
the unrepresented counter. Menu/lobby contexts without a recognized game context
may lack these snapshots. This does not capture raw keyboard/controller events,
sub-tick physical transitions, native UI input APIs other than Key.isDown, or the
ordering of repeated Key queries. The original per-tick RNG/call order remains.

Input snapshots are observational boundaries. A binding can change during the
tick; actual query results provide evidence of what the game saw at those calls.
A down value without a query means the code was available, not proof an action
was executed. Both true and false within a tick are retained without inventing
a transition timestamp or order.

## Multiplayer

The hook observes the values visible to ActionScript on the recording machine,
regardless of whether the game obtained them locally or from networked state.
If a remote player's simulation uses these virtual keys on this client, those
observations will be captured. Full remote-player coverage has not been live
verified, and local-only snapshots must not be presented as proof of remote
hardware input. The logger does not record network packets, the remote machine's
raw controls, input dropped before delivery, or authoritative remote timestamps.
A two-machine test with distinct actions per player is the next acceptance check.

## Limits and live test

No new executable or PAK modifications are required. Capture remains in the
EXE's telemetry-logs directory. Normal quit drains and closes automatically.
The new DLL has not yet been tested in the running game by this environment.
The user reported the preceding viewer/logger working; its latest capture was
not attached here. Thus the layout fix addresses a reproduced viewer cause of
jitter, not a claim that every source of missing/unstable actor data is resolved.

Test map → level → map (including a repeated visit), hold/release movement and
combat buttons, recruit an ally and quit normally. Check `input_state`,
`key_queries`, appearance roles, scene boundaries, capture flags, dropped records
and normal closure. A short new `.cctlog` and accompanying observations will let
us validate this on the user's installation. Watch capture flags/budget warnings
in busy scenes: snapshot work is bounded, but it cannot guarantee zero overhead.

# Castle Crashers native ActionScript telemetry — findings

## Evidence for 0.6.14

In the supplied vanilla MAIN, the normal melee test combines the jumping gate with nohit, hitnohit and the stomp-on-ground exception. See `f_MeleeCheckHit` in the frame 2 decompilation near lines 16,306 and 16,739. The fallback airborne path additionally checks negative body height and attacker timer. Punch group 100 number 3 lacks the matching airborne damage case. The target timer is checked separately in `f_Damage` near line 18,683. Use function and condition names if offsets differ between script exports. Mod code can change these decisions.

The capture reads the relevant existing members on dispatch. The target panel evaluates a subset of documented non-distance conditions and shows measured call evidence separately. The game can branch again for a callback, status, chance or block. A projectile loop need not dispatch one call per actor. A per-target answer cannot be proven in that case. A missing read never establishes an actual hit. The timer and nohit flag are distinct.

The supported root exposes `insane_mode`. The native tick-end event carries the read value. No difficulty inference from enemy HP, character stats or scene names is used.


## 0.6.13 evidence from the supplied vanilla files

### Placements and visual state

* In MAIN frame 2, `f_ScorpionToss` at line 32528 rotates the second body using horizontal toss speed, reverses the sign with the root facing and writes the outer body Y. In level41 frame 1, `f_AntlionPit` at lines 469–472 deactivates a victim, removes its shadow and selects `fall`. It does not zero `body_y` there. At context 24 tick 18085, UID 6149 was still on root frame 4. Its ground Y was −707, its body offset was −210.5 and the innermost clip had matrix coefficients near −0.174, 0.985, −0.985, −0.174. By 18099 the root was on frame 6 with a different 53-frame child at local Y −0.95. The stale field still read −196.5. Studio now uses that replacement clip at its recorded position. The raw variable stays available for inspection.
* The same actor tree mechanism handles the level50 Wizard. At 33659 the shield branch in EWIZARD is sprite 31 → 30 → 18 → shape 16. The inner shield is at frame 3/4, independently of the actor's 3/24 pose. At 34216, pose 16/24 has a 145-frame child with individual fragments hundreds of units apart. The viewer now rasterises separate leaves instead of squeezing an entire dispersed pose into a single atlas tile.
* At 25176 the Painter was inactive with zero HP. The visible root was at frame 5/6 and its finishing child was still at 146/205. The old helper discarded the action because the actor had stopped thinking. The new helper includes visible measured finishing frames. Alive, active and health values are unchanged.
* EPAINTER sprite 12 chooses a colour on its first frame with `gotoAndStop(_root.p_game.e_boss.mode2)`. In the supplied context 24, the Painter's brush is on frame 7 of 10 at 23342–23346 and 23349. At 23623, sprite 12 and sprite 44 remain on frame 8 while `mode2` is already 9. The observed tree selects the actual colour. No incrementing animation counter or current-mode substitution is used for that branch.
* A weapon swap uses MAIN `f_GetWeapon`, which spawns type 14 with the outgoing weapon and starts `toss`. FX sprite 881 at frame 409 selects a weapon inside `item.body.body`. Its child 875's enter-frame handler rotates `item.body` by −25.7 degrees and moves the pool object horizontally. In the supplied vanilla movie, the chain is 881 → 834 → 812 → 811. The level53 example in slot 183 shows weapon 51 at frames 409 through 426 on ticks 25097–25114. The older recording includes the rising and falling offset but lacks the deeper transform. New `visual_tree` pages preserve the matrix. This is a capture feature. The viewer has no rule that infers a rotation from those frame numbers.
* The level53 paint effect uses a 71-frame body, an 80-frame inner clip, a 43-frame shrinking clip, a 17-frame loop and a mode selector. FX sprite 129 stops on an empty frame 43. Its earlier position is also script-driven. At 23413 there were 36 `paintswirl` records. The older log does not contain the 43-frame playhead or all transforms. A generic layered visual tree records those for new sessions.
* In FX, root frame 53 contains clip 881. Its selector 834 has separate item frames. Frame 9 uses variant clip 609. Variant 12 contains coin clip 606 with 18 frames. Other selectors, including 1, 30 and 100, have nested animation too. The DLL captures complete visible pickup branches instead of choosing a single item type. At 22806 the old sample reports the outer frame 83/456, type 9, variant 12, with no inner coin playhead. No elapsed-time estimate is used.
* MAIN `f_GetPickup` creates a separate HUD transfer for certain currency pickups. FX clip 881 labels frame 379 `flytohud`. `f_SlideGoldToHud` moves the transfer towards the HUD and shrinks it. In the old Painter recording, UID 11569 decreases from 100% to 76.24%, 52.48% and 28.72% at ticks 25387, 25395 and 25403 respectively. That shrink is intentional. The legacy sample lacks the complete moving display coordinates. New recordings preserve the displayed position separately.
* The supplied executable has SHA-256 `c3c9e0aa7a59dc390841c80c63f894719a8618d6ac4cd786ea84c148eac2f75e`. A build-specific index of 1,214 string offsets lets the helper resolve supported literal English assignments offline. The ending scene at 35532 places sprite 100 on its first frame with `text1.ntext=349`. The local English entry supplies the missing programming and game design credit. The same scene includes sky6 on frame 13 of 15. The release contains offsets only.

### Evidence for sources and attacks

MAIN `f_EnemyDie` at 8538 handles preassigned weapons and item types before various random paths. `f_RandomItemSpawn`, `f_RandomGoldSpawn`, `f_RandomTreeItem` and `f_GoldDrop` appear near 14915–15024. `f_HitBarrel` chooses a supplied type or rolls a food item. A direct call to `f_ItemSpawn` alone is insufficient to identify the original decision because a supplied type 9 can also randomise a variant. New checkout evidence stores the enclosing dispatch chain and, on supported direct paths, the caller's item and weapon fields before clearing. Explicitly observed zero or undefined, an assigned value and an unreadable value have distinct meanings. Modded MAIN names are useful clues only. No attribution is inferred from a nearby kill or a random draw at a similar time.

The supported MAIN SHA-256 is `94f390e083bf4a188d41bd7b59030ee99e51129e192ef3ba17952b46dfc14f96`. Its `f_MeleeCheckHit` at 16306 receives top, bottom, left and right in arguments 7–10. `f_ProjectileHit` at 21218 uses a transformed width and different vertical checks for player targets. `f_MagicExplosionCheckHit` at 21654 compares ground distances to 60 and 30. `f_StompCheckHit` at 21719 compares 60 and 20. `f_ExplosionCheckHit` at 23676 uses per-object ranges. In level30 sprite 479, frame 58 reaches `f_FireBurn` from a geyser. MAIN `f_FireBurnHit` at 27456 uses the live zone width and a ground Y difference below 10. The overlay shows those spatial inputs. It does not evaluate elevation gates, immunity, ownership decisions, cooldowns or damage logic.


## 0.6.12 evidence

The supplied vanilla map movie calls `_root.loader.map.gotoAndStop(_root.mapname)` in its initialisation. The older game-only resolver looked for `loader.game.game`. In the 213044 recording, all 960 loaded map ticks have no normal level world. The new branch checks the clip parent chain to the actual loader and leaves the gameplay scanner untouched. This still needs a live Windows capture.

Vanilla MAIN stores the impact counter and intensity on `main`, decrements the counter and computes `rot` from the shake table, scale and intensity. It assigns `loader.game._rotation` and several background rotations, with a separate ride override. The outer game clip is placed at half the game width and full game height. The plugin captures both additional values through the existing name resolver. The viewer reads the final angle and does not reproduce the table calculation.

At level6 tick 990 the supplied log places symbol 79 under sprite 84 at frame 19 of 159. Its DefineEditText has black centred text using font 78. The player uses the ripoff pose, root 193 of 254, child 7 of 24. The button wrapper writes a literal 1 to `body.u_temp`, and `f_GetButtonArt` uses that selector. In animals.pak the follow pose has an unnamed static base clip at the ground and a separately offset body. These symbol IDs identify test evidence only. Production code walks each movie's dictionary.

## 0.6.11 changes

The native MovieClip and Scene virtual tables in the supported executable point at the same member setter in slot 4. This build observes the existing direct cell on both sides of that call. The direct table lookup runs without invoking script accessors. A repeated value is suppressed and a changed value that subsequently reverts remains visible. Cookie, actor UID, tick and context checks guard against stale references. Local variables, indirect object contents and paths outside this setter are not covered.

The verified melee path in the supplied MAIN checks `zone.hitby.weapon_critical > 0` and a zero result of `random(zone.hitby.weapon_critical)`. This precedes the separate elemental roll and multiplies attack power by four before subsequent damage handling. The target can already be at zero health. `f_ShowVal` carries the critical flag in its fourth argument. Healing and the beefy countdown can share number assets without a crit. No roll is inferred from seeing a large number.

`tests/within_tick_test.cpp` exercises the wire format and repeated transitions. `tools/emulate_writes.py` uses the DLL and its matching debug file, compiler layouts and the same local reference inputs as `emulate_native.py`. It executes the actual setter via the compiled observer on synthetic cells at two image bases. It checks order, stack cleanup, preserved registers, disabled capture, inactive tick and changed allocation. No game binaries or data files are included.

Original analysis: 5 December 2026; RNG/scene update: 6 December 2026. Scope: supplied executable/assets, plugin loader, user captures and TAS research lead, public reverse-engineering sources, static native analysis, and isolated execution of selected native routines. No Castle Crashers process was available to run in this environment.

The result is a compiled, guarded Windows x86 DLL with an implemented observation path for ticks, player/enemy properties and function entry/return. The native method ABI and property layouts were exercised using the executable's own instructions in Unicorn. **Three user captures establish native gameplay observation; the latest also validates RNG state/calls and scene names.** The rng-state-2 startup diagnostic correction has offline validation; see RNG_LIVE_CAPTURE.md. Current auto-stop-1 adds a guarded normal-exit hook and removes STOP-file polling; static evidence, compiled-instruction tests and the remaining live acceptance test are in NORMAL_EXIT.md.

## Inputs and method

| Input | SHA-256 |
| --- | --- |
| `castle(5).exe` | `c3c9e0aa7a59dc390841c80c63f894719a8618d6ac4cd786ea84c148eac2f75e` |
| `main(20261204-185237).pak` | `94f390e083bf4a188d41bd7b59030ee99e51129e192ef3ba17952b46dfc14f96` |

The executable is PE32/i386, preferred base `0x00400000`, image size `0x0048d000`, PE timestamp `0x6a4d42bf`. Its `.text` is packed on disk and `.bind` contains SteamStub data. Static analysis used a separate decoded code image; the supplied file was never changed. The DLL waits for normal unpacking in the running process. No unpacked executable or unpacker is distributed.

The PAK contains `MAIN.COK6.NREC`. A separate analysis copy was decrypted using the algorithm in ethteck/castlecrashers, with its checksum/footer checks. The result has an `FWS` header, version byte 6, nominal 30 fps and four timeline frames. Its declared SWF length is 917,102 bytes; the decrypted buffer contains two additional padding bytes. No decrypted assets or decompiled scripts are included in this deliverable.

worstcc's `castle-tools` identified the appropriate asset-format fixes and linked the customized JPEXS work. Exporting with the **`castle_crashers` SWF profile** is essential: ordinary Flash decoding produced malformed control flow. The successful analysis command was:

```text
java -Djava.awt.headless=true -jar ffdec.jar -swfProfile castle_crashers -export script OUTPUT MAIN.swf
```

The worstcc5 build exported 213 scripts successfully. Some generated register-variable names remain imperfect; function headers, the pool/slot loops and the underlying bytecode/native instructions were used as evidence, rather than treating the decompiler's complete output as authoritative.

## Runtime architecture

This executable contains a native C++ SWF/ActionScript interpreter with an AVM1-style stack machine, custom opcodes and game-specific built-ins. It is not safe to import Adobe AVM2, Scaleform or an Xbox port's layouts. Evidence includes:

- Native RTTI for `MovieClip`, `Scene`, `Function`, `FlashString`, `Array` and allocation classes; no CLR header.
- DefineFunction2 (`0x8e`), CallFunction (`0x3d`), CallMethod (`0x52`) and Return (`0x3e`) bytecode paths in the supplied PC executable.
- An opcode-handler table at VA `0x005c5960` and an interpreter loop in `0x0050f940`.
- Interned 16-bit names, compact property cells, a native temporary-value pool and separate operand/scope/function stacks.
- Custom actions `0x70`, `0xa0`–`0xa4`, corroborated by worstcc's profile; native built-ins include `HiFps_ResetRecursive`.

Addresses below are **preferred-base virtual addresses** unless marked RVA. Live addresses are `module_base + (VA - 0x00400000)`. These values apply only to the hashed supplied executable.

## Dispatch, arguments and return values

| Native location | Evidence and role |
| --- | --- |
| `0x0051b2e0` / RVA `0x0011b2e0` | MovieClip/Scene virtual method slot 5; native/script method dispatcher; hook target |
| `0x0051b836`–`0x0051b863` | Passes name, argc, argv, output and abort to script state at receiver `+0x108` |
| `0x0050f940` | Finds Function in script-state `+0x2c` table, falls back to variable/alias resolution, binds arguments and interprets code |
| `0x0050f9c0` | Reads `argv[i]`, parameter register byte `Function+0x38+i`, then register-cell pointer at `Function+0x48+register*8` |
| `0x0050face` | Reads handler from `0x005c5960 + opcode*4` and calls it |
| `0x00511cd0` | CallFunction handler; constructs pointer-array arguments and invokes virtual method slot 5 |
| `0x00513580` | CallMethod handler; dispatches through the selected object's virtual method |
| `0x00511f30` | Return handler; pops a temporary and copies object/type/payload to the caller's output buffer |

Confirmed method ABI:

```cpp
// x86 MSVC thiscall; callee returns with ret 0x18.
void MovieClip_CallMethod(
    MovieClip* receiver,    // ECX
    VM* context,           // [entry ESP + 0x04]
    uint32_t name_id,      // +0x08; low 16 bits are the interned ID
    int argc,              // +0x0c
    RawValue** argv,       // +0x10; argv[i] is a 16-byte temporary
    RawValue* result,      // +0x14; actual AS return value
    bool* abort);          // +0x18
```

The script dispatcher at `0x0050f940` takes `script_state` in ECX and the remaining five arguments on the stack, returning with `ret 0x14`. The AS result is **not EAX**. Capturing arguments after the original call would risk seeing released/reused temporaries, so the DLL copies them before dispatch and copies the result immediately after return. Formal argument ordering was exercised by the native register-binding path.

Function objects contain code length at `+0x22` (u16), register-mode discriminator at `+0x24` (u16; 1 selects the function register path tested here), register count at `+0x2a` (u16), bytecode pointer at `+0x2c`, saved scope at `+0x30`, and constant-pool reference at `+0x34`. The full allocator/closure semantics are not reconstructed or invoked by the DLL.

Representative opcode mappings read directly from this image:

| Opcode | Handler VA | Meaning |
| --- | --- | --- |
| `0x1c` | `0x00510ee0` | GetVariable |
| `0x1d` | `0x00510fb0` | SetVariable |
| `0x3d` | `0x00511cd0` | CallFunction |
| `0x3e` | `0x00511f30` | Return |
| `0x4e` | `0x00512ed0` | GetMember |
| `0x4f` | `0x00513190` | SetMember |
| `0x52` | `0x00513580` | CallMethod |
| `0x8e` | `0x00514940` | DefineFunction2 |
| `0x9b` | `0x00514c80` | DefineFunction |
| `0xa0` | `0x00514fa0` | Custom PushGetVariable |
| `0xa1` | `0x00515040` | Custom PushGetVariable2 |
| `0xa2` | `0x00515140` | Custom PushGetMember |
| `0xa3` | `0x00515330` | Custom PushSetMember |
| `0xa4` | `0x005154b0` | Custom PushDefineLocal |

A generalized observer is feasible at these interfaces. The implemented hook covers MovieClip/Scene methods, including script functions reached through that dispatcher. A call through an alias is labeled with the dispatch alias. Other native object classes, inline actions, property writes and local-register changes need additional observers; `trace_all` is not a universal instruction trace. The implementation deliberately never calls a game getter or enumerator that could change reference counts or execute code.

## Native memory representations

| Structure | Confirmed fields | Supporting native code |
| --- | --- | --- |
| Object base | `+0` vtable; `+4` dictionary count; `+8` entry pointer; `+0x18` type; `+0x1c` u16 reference count | `0x0051db60`, `0x005156d0`, object-copy helpers |
| Dictionary entry | 8 bytes: u16 name at `+0`, pointer at `+4`; sorted by name ID | `0x005156d0` (linear lookup below 4 entries, binary otherwise) |
| Property Cell | 12 bytes: object pointer `+0`, tag `+4`, primitive payload `+8` | `0x0051db60` reads payload at `+8` and writes result at `+0xc` |
| Temporary Value | 16 bytes: object pointer `+0`, type `+4`, pool-use byte `+8`, primitive payload `+0xc` | `0x005157d0`, `0x00511f30` |
| Name table | `+0x14` count, `+0x1c` array of `char*`; ID 0 is empty | VM access and name-resolution code near `0x00522859` |
| MovieClip children | First child `+0xc8`, next sibling `+0xbc`, instance-name ID `+0xb2` | `0x0051cf6b`–`0x0051cf91` |
| MovieClip fallback | Table header at `+0x134`; entries point directly to objects, not Cells | `0x0051cf93`–`0x0051cfb8` |
| MovieClip incarnation | u32 at `+0xe8`; assigned from allocator counter | Getter `0x00518f80`; assignment `0x0051fff1`; reset `0x00519210` |

Tags confirmed for this path: undefined `0x80000000`, bool `2`, integer `4`, string/intern ID `8`, binary32 float `0x10`, Scene `0x40`, Array `0x80`, Function `0x200`, MovieClip `0x400`. A property Cell uses tag `1` for an object reference; its actual type comes from the referenced object's `+0x18`. Treating Cells and temporaries as the same struct would read incorrect health/coordinates.

`MovieClip::GetMember` at `0x0051cf40` tries built-in getter slot 24 first, then the dictionary, child names and fallback table. The DLL reproduces the **dynamic dictionary/child/fallback portion only** with guarded, bounded reads. Built-in transform properties and prototype/accessor semantics are not implemented.

VM fields traced in this image:

| Offset | Meaning |
| --- | --- |
| `+0x58` | Root Scene |
| `+0x5c` | Shared/base Scene used by interpreter context resolution |
| `+0x2618`, `+0x2718` | Scope pointer stack and depth |
| `+0x2e24`, `+0x2ea4` | Function pointer stack and depth |
| `+0x2f2c` | Name-table pointer |
| `+0x2f64`, `+0x4304` | Operand Value-pointer stack and count |
| `+0x4308` | Start of 1,256 temporary Value slots, 16 bytes each |

MovieClip `+0x104` and script-state `+0x108` context links are assigned in `0x0051cb60`. Do not apply these PC offsets to another platform or executable version.

## Players, enemies and reuse

The supplied MAIN function headers and loops establish:

- Players: `_root.loader.game.game["p" + number]`; defaults 1–4. `f_SpawnPlayer(u_num,n_type,x,y)` obtains its player from this location.
- Enemies: `_root.loader.game.game["e" + number]`, from 1 through `_root.total_enemies`.
- Logical state: dynamic `x`, `y`, `health`, `active`, `alive`, `health_max` and `body_y` properties. Scripts assign both `x/y` and `_x/_y`; the latter are render transforms and can be interpolated.
- `f_NewEnemy(name,total_val)` searches a named pool for an inactive clip, sets it active, resets interpolation and returns it, or returns 0 when exhausted.
- `f_InsertEnemy(zone)` finds an inactive `eN` slot, stores the object alias and writes `zone.e_pt`.
- `f_Damage(zone,damage_pow,damage_type,damage_flags,recoil_x,recoil_y)` checks health/invincibility and applies damage logic; early exits return undefined.

The f_Damage DefineFunction2 header starts at SWF offset `0x48e46` (name at `0x48e49`). Other inspected definition names occur at `0x1f803` (f_NewEnemy), `0x1f8b0` (f_InsertEnemy) and `0x31480` (f_SpawnPlayer), relative to the separate decrypted SWF buffer, not PAK or executable offsets.

Native allocation cookies alone cannot identify every script-level enemy life. The DLL adds a monotonic observation UID, watches f_NewEnemy results and successful insertion aliases, and detects inactive-to-active transitions between snapshots. It logs inactive slots rather than discarding carried state. See LOG_FORMAT.md for cache limits and the unverified cases in arbitrary modified spawn logic. This is not yet a definitive lifecycle model for every enemy and mod.

## Tick boundary

`0x005226c0` is the native VM update. Its optimized ABI passes delta in XMM1, so it is not hooked using an assumed ordinary C++ float signature. It checks ready state at VM `+0x2f49`, pause at `+0x2f3d`, and positive delta before the root advance. The counter at `+0x2f40` increments earlier and therefore is unsuitable as the sole simulation-tick source.

The actual root advance call is:

```text
0x0052275a  mov ecx,[esi+0x58]   ; root
0x0052275d  push 0
0x0052275f  mov eax,[ecx]
0x00522761  call [eax+0x48]      ; virtual slot 18
0x00522764  ...                 ; return address used by the filter
```

The target is `0x0051c090`, a thiscall method with one stack argument and `ret 4`. It also recurses through child MovieClips, so the DLL filters **the exact root caller**, not every invocation of that method.

`SWFNode::Update` at `0x004fdac0` takes an ordinary stack float, calls the VM update at `0x004fdaf8`, then updates child nodes. Its wrapper lets the logger mark root entry and sample after queued actions and child updates finish. Calls in child nodes using the ancestor VM are associated with the ancestor's active tick scope. Root advances outside this wrapper are counted as unscoped diagnostics rather than invented ticks. Multiple root advances within one wrapper are flagged as incomplete snapshots.

This establishes an execution boundary tied to the native update, with no render hook or wall-clock tick synthesis. **Live gameplay-context median intervals were approximately 33.34 ms in both supplied captures.** Rendering independence, pause behavior, loading, multiple roots and high-FPS modifications remain to be checked. The second capture also reports 42 unscoped advances. A dormant root can receive an advance call without changing gameplay. The counter is explicitly an observed root-dispatch count until those checks pass; a nominal 30 fps SWF header alone is not proof.

## Observation cost and integrity

The current build writes logs into `telemetry-logs` beside the running executable, resolving the EXE path separately from the plugin DLL and its INI.

Gameplay VM reads happen synchronously on its first observed owner thread. Other-thread accesses are skipped and counted. Callbacks copy bounded records to an 8,192-entry MPSC queue; only the writer serializes JSON and writes disk data. Snapshot work defaults to a 2,000 μs budget; this is checked between entities and can overrun by the cost of one entity (or an optional diagnostic dump). Name indexing, function hooks and native call overhead are additional costs. No zero-overhead or determinism claim is made.

RNG observation uses a separate 16,384-entry fixed-record queue and binary companion; it does not share the selected AS-call budget. Its global MT hooks retain unscoped calls and flag observed concurrent mutations rather than serializing game execution. See RNG.md for checkpoints, record formats, sampled cost and coverage limits.

FP state (FXSAVE/FXRSTOR) and Windows last-error state are preserved around observer work. Event buffers are in separate non-inlined helpers so they are not retained through nested AS function calls; the compiled call wrapper reserves only `0x30` bytes of local stack before outgoing arguments. Guarded SEH catches access violations only during observer copies, not exceptions raised by the original game call. There are no VM writes or reference-count adjustments.

MinHook performs a one-time thread suspension/code patch during installation. The DLL remains pinned and hooked after capture stops; callbacks then forward directly. It is never safely hot-unloaded. The exact EXE hash and masked code checks reduce accidental incompatible-build hooks; they are not sophisticated tamper protection. Timing, thread ownership, abnormal unwinding and coexistence with other native mods require live validation.

## Verification status

| Functionality | Evidence completed | Remaining |
| --- | --- | --- |
| x86 DLL build | Linux cross-build and PE checks; loader-fix-1 launched in the user's game and produced gameplay records | Windows standalone proxy/smoke execution; auto-stop-1 normal-exit and retained warning-correction game tests |
| Supplied cc-plugins loader | Observed ABI and unload behavior disassembled/emulated; user confirmed corrected launch and supplied a successful capture | Additional configurations; see LOADER_FIX.md and FIRST_LIVE_CAPTURE.md |
| Property layout | Native getter instruction tests and live numeric player/enemy coordinates and health | Compare exact values with video and other mods |
| Function arguments/results | Native ABI tests plus 138 paired live f_Damage calls (112 with six supplied arguments, 26 with three) and readable returns | Additional functions, aliases and nested cases |
| Dynamic member reader | Native evidence plus C++ tests for cells, children, fallback tables and bounded faults | Mod-specific accessors/aliases |
| Buffered queue | Four-producer integrity/capacity/wrap tests; first live log reports zero drops and file errors | Controlled total-overhead comparison and longer captures |
| Tick identification | Root boundary traced; live gameplay-context median interval 33.3458 ms | Rendering independence, pause/loading semantics |
| Enemy UID lifecycle | Pool source and allocator analysis/tests; live capture includes 17 enemy IDs and spawn events | Same-tick reuse and every mod's spawn paths |
| Scene names/loading | Live rng-state-1 capture has correct scene names and loading/loaded transitions, including map and mapsoulfly | Additional mods and rewritten transition logic |
| Automatic completion on normal exit | Guarded native CRT exit tail, compiled detour/trampoline at two bases, finite wait and completion signaling checks | Real Windows normal quit/window close and final files; see NORMAL_EXIT.md |
| Native RNG state and random(n) | Live capture: 7,731 raw outputs, 7,816 calls, 205 subsequent full-state comparisons all match; compiled constructor/negative tests at two bases | Total overhead, concurrent/alternative generators, live confirmation of rng-state-2 warning correction |
| Log readers | Gameplay milestone in both live captures; binary RNG continuity, missing-data and corruption tests | Additional mods; invalid/concurrent runtime cases |
| Asset preservation | Input hashes rechecked; no assets written by DLL; no game executable or asset archives packaged | Optional user's before/after asset hash check |

`tools/emulate_native.py` can reproduce the instruction tests with the exact executable and an unpacked `.text` section relocated back to preferred base. It creates synthetic VM memory and runs the real functions, not a reimplementation. It does **not** launch the game, test MinHook installation, exercise the loader or demonstrate gameplay telemetry. The successful transcript is in VALIDATION.txt.

The separate `tools/emulate_loader.py` tests startup entrypoints against the supplied loader. Its Windows APIs are stubbed and its worker is not executed. The initial failing-build user log contained only a session header. The loader incompatibility identified after that report is documented in [LOADER_FIX.md](LOADER_FIX.md). A subsequent loader-fix-1 capture confirmed gameplay telemetry; see [FIRST_LIVE_CAPTURE.md](FIRST_LIVE_CAPTURE.md).

## Public sources and attribution

All repository material was consulted read-only for research. None of the existing mods' gameplay modifications are part of this observer.

- [worstcc/castle-tools](https://github.com/worstcc/castle-tools), commit `b8a9c750c8667ae0cc641d867457105ea1d76cac`: asset cryptography/format handling and customized decompiler pointers.
- [worstcc/jpexs-decompiler](https://github.com/worstcc/jpexs-decompiler), inspected tree `84baaf560ff068c309425e4b30dc1f70e2501614`, release [worstcc5](https://github.com/worstcc/jpexs-decompiler/releases/tag/worstcc5): Castle Crashers profile and custom-action decoding.
- [ethteck/castlecrashers](https://github.com/ethteck/castlecrashers), commit `fc59b55300b44d8beb53f2cfbb6bcad570e9ae09`: independent asset decryption reference.
- [MrRobotoDomoArigat0/CastleBots](https://github.com/MrRobotoDomoArigat0/CastleBots), commit `a9e6ae8ef60785b392d8fc85041231f7c16b0300`: existing native DLL mod, runtime-name/property research and matching PC MovieClip method address. All hook addresses used here were checked against the supplied executable; this project's behavior was not used as a substitute for ABI verification. Its MIT notice is retained for attribution.
- [GTTeancum/Castle-Crashers-X](https://github.com/GTTeancum/Castle-Crashers-X): useful interpreter architecture comparison for the Xbox build. PC layouts and DefineFunction2 handling were established separately.
- [TsudaKageyu/minhook](https://github.com/TsudaKageyu/minhook/tree/v1.3.4): vendored native detour library, BSD-style license included.
- [mstorsjo/llvm-mingw](https://github.com/mstorsjo/llvm-mingw/releases/tag/20261202): cross-compiler used for the binary.

The first acceptance milestone is now evidenced by the user's loader-fix-1 capture: readable player/enemy state and paired f_Damage calls. See FIRST_LIVE_CAPTURE.md for counts and limitations. The subsequent live RNG capture confirms native output/state consistency and scene names; the initialization-warning correction is documented in RNG_LIVE_CAPTURE.md. Full cadence, performance and identity-coverage validation remain separate checks.


## 0.6.8 display list evidence

The supplied executable loads placement depth and subtracts 0x4000 at 0x52327c. It reads the character index at 0x5232c8 to 0x5232e6, uses it for the symbol dictionary lookup at 0x5234a3 to 0x5234c6 and stores it at +0xb0 at 0x52350c. The signed display depth goes to +0x20. The placement matrix reader at 0x518600 scales the two diagonal entries by 100/65535, the two skew entries by 1/65535 and the translations by 1/20. The reader preserves the native floating-point components. The 0.6.7 visibility and frame fields apply to movie clips only. The field at +0xb4 is retained uninterpreted. Test matrix orientation, live shape presence and clip ownership against a new Windows capture.

The verified modded PAKs contain two nested clips named `game`. In level14 the outer game symbol is 110, the inner one is 109, and the backdrop symbols 8 and 11 are siblings of 110. These numbers are examples only. The DLL follows the named world path and native ancestry. It checks the resolved `loader`, falls back to the verified immediate holder, and otherwise captures only the inner world. The C++ fixture tests these three outcomes. The actual game process remains unverified.

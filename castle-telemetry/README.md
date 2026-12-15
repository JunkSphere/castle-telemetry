# Castle Telemetry — native DLL proof of concept

## Open Studio

Extract the entire Windows ZIP and open `castle-telemetry-studio-v0.7.1.exe`. Keep the `resource_packs` folder beside that EXE when moving Studio. Vanilla 3.3, Troll Mod 5.1.2, Crusades 2.1 and BossR 2.0 are included in the full Windows download. Open **Resource packs** to check that each says **Found**. Hover over a row to see the exact path.

Extract this version into a new folder. The essentials ZIP contains the two plugin files, Studio, four packs and `NOTICES.txt`. The Git repository holds the source, sample INI, synthetic examples and build instructions separately. Install the matching DLL and helper together in `CastleCrashers\plugins`. Keep your loader, other mods and personal INI.

## Finding tools in 0.7.1

The opening screen accepts a recording or a part from a complete set. **File** contains Open recording, Recover log, Auto artwork and Embed artwork. **Export** contains the range exporter, the original streams, compact copies and sharing options. Set the part size there. **View** controls the workspace. Search **Display** for an individual option. On smaller screens, look under **More**, **More views** and **Panels**.

**Resource packs** shows the name and version stored in each new pack. Hover over a row to see its file. The status indicates file discovery. Studio validates the index and checks the data it reads. Changing a label cannot make one pack supply another pack’s missing artwork.

## Optional Windows updates

1. Use **Check for updates** in Studio. By default Studio checks only when asked. Tick **Check at startup and ask before updating** to check in the background when opening Studio. Startup checks prompt only if there are changes. A manual check also displays connection errors.
2. To update an existing game installation, choose **Choose game plugins folder…** and select `CastleCrashers\plugins` beside `castle.exe`. Keep exactly one matching versioned recorder DLL and artwork helper there. This selection persists until **Stop updating the game folder** is used. A new game installation needs its first pair copied by hand.
3. Review the paths and download size before pressing **Download and install**. **Not now** leaves the installation alone. Close Castle Crashers, let the helper finish, pause playback and finish any file operation first. Keep Studio open while it installs.
4. **Restart Studio** loads the new files. Keep the versioned EXE name. If you made a shortcut, point it to the new version. Save any session work before restarting.

Checks contact the public `JunkSphere/castle-telemetry` release on GitHub. The requests contain no recordings, names, local paths or settings. Recording, artwork preparation and replay work offline. The check retrieves release information and verifies the file index against GitHub’s SHA-256 digest. Downloads of the program and packs require approval. Studio requests just the changed sections when possible. A server that returns a full ZIP may require the whole download.

The standard portable installation includes the Studio EXE, two plugin copies, official resource packs and notices. New official packs are offered with a release. The updater leaves custom packs, other plugins, the loader, INI files, game data and recordings in place. It stages and verifies files before installing and keeps previous files as `.bak` in `telemetry-update-backups` under the relevant installation root. If installation fails, it attempts to restore moved files. After a power loss, check those folders and the installed version numbers before starting the game. Keep a single matching pair in the game’s plugins folder.

Keep Studio in a separate writable folder. Windows may prevent writing to the game’s plugins folder. In that case, turn off game folder updates, update Studio, then copy the pair by hand using File Explorer. Studio does not elevate itself.

## Recording and resource packs

The packs use game and mod versions in their names. The Crusades pack contains only version 2.1. BossR has two PCM WAV files with .xma names and three movies with stale frame counts. Studio accepts those PCM files and the extra complete frames of properly terminated root movies. BossR's conditional weapon code does not supply a complete table of expected stats. Use recorded values when a reference is unavailable.

**Held but unchecked · Jump** means that Jump was down at a tick boundary and the recording contains no check of that input code. **No input** means that none of the mapped checks returned true and Studio saw no unchecked hold in the available observations. An incomplete mapping can give **No confirmed input**. The Inputs tab also shows unchecked holds when other checks succeeded.

### Why artwork runs after exit

The recorder captures placements, frames, inputs and file fingerprints. Processing the matching PAKs, preparing the artwork that appeared and writing the ready copy takes extra CPU and disk work. The helper runs it after normal exit. Leave the same mod in place until the report appears in `telemetry-logs/ready`. The original capture stays available even if the artwork step fails. Resource packs can replace matching assets when saving a smaller copy. They do not describe the events in your session.

## Weapon stats

Open **Analysis → Weapon stats**. The initial range is the current scene. Select **Whole context** to cover that context’s full timeline, or enter inclusive tick numbers. Select a row to compare its eight recorded values with the base values in the chosen MAIN. **First** and **Last** jump to that actor. Double-click a row to jump to its first tick. **Copy table** copies the filtered results for a spreadsheet. You can bind a key to this analysis in Settings.

**Different IDs** finds a difference between the actor's `weapon` field and the ID given to `f_WeaponStats`. A prop, costume or scripted handoff can change the displayed item and leave every bonus intact. The most recently observed draw frame comes from `f_Weapon` and can refer to an earlier draw. A repaint or hidden weapon can make the visible artwork differ from the selector.

**Stat differences** compares strength, defense, magic, agility, critical denominator, magic type, magic chance and required level. It also shows conflicting assignment evidence. The base values are the ones assigned in the recognised `f_WeaponStats` switch. A level or another function can change them later. Matching literal assignments from the selected level script appear alongside the results. They show where the values occur in the script. They cannot establish which branch executed or which object was affected. These comparisons do not decide whether a run is legitimate.

For example, Vanilla level43's `f_BringHorn` changes the Saracen's display to 97 for a map handoff. Level10 defines a different function with the same name and sets the peasant's display to 98 for the horn. Both use 101 afterwards. Search for `f_BringHorn` with the corresponding level pack or embedded scripts selected to find matching differences. Where no script assignment is recognised, the comparison still shows the recorded fields.

The list groups adjacent identical observations for the same actor, slot and scene. Counts are intervals, not attacks or unique items. Inactive slots, missing identities and incomplete ticks do not create matches. A dash marks an unavailable field. **Incomplete** includes unknown assignments, absent rules and partial samples. In **Inspect**, expand **Weapon stats** to compare just the current actor.

Keep `weapon_calls=1` and `combat=1` for weapon and damage events. Use `all_attributes=1` to see all available actor fields. The new plugin retains fresh assignments during activation and adds the cached attacker's stats ID and original assignment tick when available at damage entry. It reads no additional script variables for this check. Older recordings can also work. An **Activation call** links a call before a UID change only if it occurred on the activation tick and the preceding inactive sample and active actor match in slot, object and allocation cookie. Prior bonuses are never copied from a slot occupant. **Selection baseline** identifies an assignment preserved when exporting a clip. It adds no synthetic function call.

## Player names, RNG and sound

### Make a test recording

1. Exit Castle Crashers. Keep the existing plugin loader and unrelated plugins. Replace the old telemetry DLL and artwork helper together with the versioned pair in this download’s `plugins` folder. Remove older copies of the telemetry DLL from that folder.
2. Both `player_names=1` and `sounds=1` default to on under `[telemetry]` in `plugins/castle-telemetry.ini`. Existing INIs still work. For the new display capture defaults, set `world_budget_us=0` and `placement_budget_us=0`. Removing time cutoffs can cost more on very busy screens.
3. Start a short session, use two player slots if available, change scenes, and quit normally. For online testing, have a player join and leave. Compare the names on **Inputs** with the in-game slots. Check a distinct sound such as a hit, then a music change. The new rows can be inspected on the original log before artwork finishes.
4. Open the updated Studio with the included `resource_packs` folder beside it. **Inputs** and the Positions input strip show the current player names where captured. **Sounds** shows audio requests in sequence order. Under **Analysis → RNG coherence**, check the entire recording, the current scene, or an inclusive tick range.

Names can identify local and online players. Tell other participants before sharing a recording. Setting `player_names=0` disables the dedicated channel. Other recorded screen text, script arguments or paranoid-mode data may still contain names. Review the recording before sending it. The plugin does not access a microphone.

Names come from the four human HUD slots, lobby fields or observed tag results. A local controller port is mapped to a slot only when the association is unique. Unknown values stay absent. A mod can bypass these paths. Older recordings lacking these events cannot provide names or audio retrospectively.

### RNG coherence

Castle Crashers uses a Mersenne Twister with 624 32-bit state words. It expands a seed by multiplying the previous word by 69069 with 32-bit wraparound. A different seed routine can produce a different sequence even when the generator is called MT19937. Studio follows the shared generator across contexts, compares full checkpoints and tick indices, and verifies raw draws. It links each recorded `random(n)` result to its draw and checks the converted bound and masked remainder. An undefined argument, zero or one normally yields zero without consuming a draw.

**Coherent** means the checks agreed. **Mismatch** indicates contradictory recorded values. **Incomplete** indicates gaps, unverified conversions or other evidence problems. **No rolls to check** is a separate outcome. A matching recording does not prove a run was unmodified. Choose a finding to inspect a scoped RNG event. Use **Copy report** to share the results. Global coverage issues remain visible when you narrow the range.

### Audio playback and resource packs

Open **Sounds → Sound playback** and press Play. Sound starts muted on a fresh installation. Volume and playback preference persist. Use **Previous sound**, **Next sound** and **Preview once** to check particular requests. The optional Windows output backend needs XAudio2 2.9. Sound capture, inspection and RNG analysis also work with playback off.

Playback follows forward tick crossings, including ticks skipped by the display. Pausing stops active voices. Scrubbing or opening a clip cannot recover music or loops that began earlier. Individual samples retain their original speed. Mixer scheduling, master volume, looping transitions and output can differ from the game. The telemetry records native requests and settings. A request alone cannot confirm audible output. There is no reconstruction from attacks, input, animation or RNG.

The standard vanilla pack includes artwork, sound effects and music in one file. Troll Mod 5.1.2 supplies additional artwork. Its original mod audio was unavailable. Crusades 2.1 and BossR 2.0 include their additional artwork and supported sound files. Shared vanilla material appears once. Keep the packs alongside one another in `resource_packs`. An artwork recording described as self-contained embeds its visual assets. Audio playback still uses the packs.

**Resource packs → Build resource pack from data folder…** reads a mod’s `data` directory recursively and saves a new pack beside Studio in `resource_packs`. Use a writable installation folder. Enter the display name and version before building. Studio saves them inside the pack. Share that pack together with the base pack and any smaller recordings that need it. This collects supported vector bodies, XWMA clips and 16-bit PCM WAVE audio. Other art remains embedded in the recording. The command-line equivalent is `castle-telemetry-studio-v0.7.1.exe pack-mod "D:\MyMod\data" --name MyMod`. The optional `-o` argument selects the output directory. Only use trusted packs.

The generator compares candidate bytes before dropping duplicates. A distinct resource with an equal digest stops the build. Smaller visual copies likewise compare candidate bytes. The recorder’s writer hashes the first observed game audio file at each supported path during a session. It stores the full SHA-256 in the event. Playback verifies the pack member by SHA-256. The log does not carry the original sound bytes for a second byte comparison, so this relies on digest matching. Avoid changing files during the session. An unknown or missing digest will leave the cue silent.

## Long campaigns in 0.7.1

Open an old recording directly in this version. If the previous artwork helper reported “Asset manifest exceeds 128 MiB”, the original capture may still be complete. Select **Auto artwork…** and point it at the matching `CastleCrashers\data` folder. Keep the original until the new `-art.cctlog` opens. For a split recording keep every part together and open one part. The Windows ZIP includes the four resource packs. A self-contained artwork recording does not need them.

The helper streams manifest data, reuses the verified compressed gameplay and RNG frames, and prepares poses in parallel. There is no fixed quota on the total campaign length or artwork manifest. The available RAM, free disk, individual input validation and binary field widths still matter. For Windows artwork generation leave room for the output, temporary image data and a 1 GiB reserve. The optional small-copy and export tools share this reader.

Studio uses recorded placements to choose the active artwork during scene changes. It preserves verified empty animation frames and reads gradients and more localised text. If a PAK supplies a literal English label but its embedded font lacks the glyphs, Studio can use a substitute font. It does not substitute a sample score or authoring placeholder for missing runtime text.

For new captures, install the matching DLL and helper together. With motion and scenery enabled the recorder retains player branches and adds visual trees for animal orbs and projectiles. This can increase log size and capture work. Existing custom INI files keep their explicit budgets. In the `[telemetry]` section, `placement_budget_us=0` and `world_budget_us=0` disable the time cutoffs for these passes. To restore the old time budgets use 1100 and 750 respectively. The display tree format represents up to 65,535 nodes with one-based parent indices. Invalid pointers, cyclic display lists, unsafe nesting, queue saturation and disk errors still require guards. A partial tree is never filled in from its neighbours.

**Recorder diagnostics** appear in the final status record. `context_unready` counts uninitialised or unreadable VM headers. `context_overflow` now counts actual storage allocation failures. `placement_timeouts` counts elapsed limits for level and screen tree passes. The earlier overflow field combined unrelated cases and cannot establish how many ticks were missed.

To run the read-only renderer audit on a local artwork recording, use a new output directory.

```powershell
.\castle-telemetry-studio-v0.7.1.exe audit-render ".\session-art.cctlog" -o ".\audit" --jobs 4
```

Wait for `complete.txt`. Each reader writes a tick table and a grouped diagnostic table. `images.tsv` lists decoded images. A resolved placement checks the renderer's inputs and drawing path. Visual differences in the game still require an in-game reference for confirmation.

## Recover gameplay and artwork in 0.7.1

### If the game crashed

1. Wait for Castle Crashers to exit. Click **Recover log…** in Studio, then **Choose recording…**. Select the original `.cctlog` from `CastleCrashers\telemetry-logs`. If you opened an unfinished log directly, Studio may already have filled this in.
2. Check **Recovered copy**. Studio suggests an unused filename beside the original. Choose **Save as…** to save somewhere else, then **Recover copy**.
3. Studio opens the new file and shows the last complete tick it could verify. That tick may be earlier than the crash. A partial tick can contain input without a full world snapshot.
4. If the copy needs artwork, the next screen offers to add it. **Continue without artwork** opens the recording as it stands. Use **Add artwork…** by the recovery banner at any time to come back.

### Add artwork to an existing recording

1. Open your recording and click **Auto artwork…**. Enable **View → File tools** if the button is hidden. If you just recovered a file and see the game data step, start there.
2. Check **Game data folder**. Choose the `data` folder that contains the PAKs used during the run. For a standard Steam installation, select `C:\Program Files (x86)\Steam\steamapps\common\CastleCrashers\data`. Studio suggests that folder or one near your recording if it can find it. Check the installed mod version before continuing. You can select the CastleCrashers installation folder itself when it contains `data`.
3. Under **Copy with artwork**, check the suggested filename or choose **Save as…**. Click **Build artwork copy**. Studio opens the new file and lists any skipped artwork. The source stays unchanged.

The `resource_packs` folder supplies shared images and shapes to linked recordings. Rebuilding from a raw capture requires the game’s PAKs. If two different files have the same level name, try a copy of the correct mod data folder containing only the active version of that level. You can also choose a specific mod level folder to add just its scenes.

## Difficulty on the timeline

The difficulty readout is next to **Scene visit** under the timeline. It follows the selected tick even while Studio loads the picture. If the recording has no usable mode for that tick the readout says **Mode unknown**.

## Install the recorder if needed

1. Close the game. Keep your existing `dinput8.dll`, ping fix and custom INI.
2. Move any old Castle Telemetry plugin and helper out of the game’s `plugins` folder. Copy both files from the new `plugins` directory into it. Keep only one telemetry DLL installed. Leave `resource_packs` with Studio.
3. Start and close the game normally. Open a recording from `telemetry-logs/ready` under the game directory.

## Features introduced in 0.6.14

### Graphs and custom analysis

Open **Analysis → Graphs** for health. Choose **Rolling DPS** for the trailing second of effective damage, or search for a recorded field under **Choose field**. Use the legend to hide individual series. Hover for the underlying values, click to seek and use **Copy values** for tab-separated data. For a single enemy, select its tag, choose whether to follow its ID or slot and click **Graph** beside a numeric field in **Inspect**. The initial range is the current scene. Endpoints are inclusive. Press **Run** after changing them.

**Analysis → Custom analysis** opens the formula editor. Each existing report has **Show / edit code**. The formulas use the same evaluator in the detail reports and in the editor. Editing a copy leaves the shipped preset intact. The detailed panels still provide navigation and extra evidence. Script runs use the selected context. Opening the whole-recording slot report in the editor selects the entire current context. Save and open plain text `.ctcalc` files to exchange formulas. A file opened from disk waits for **Run**.

The program below plots P1 health, marks the first low-health tick after a crossing and counts how long P1 was below 100 HP.

```text
on players
when slot == 1
let low = health < 100
plot HP = health
plot DPS = rate(damage_tick, 30)
sum low_seconds = low / 30
mark crossed = low && !prev(low)
```

Use the next example to compare horizontal positions on one scale. It shows gaps when either character's X is missing. The enemy reference follows a slot.

```text
on ticks
plot P1 = p1.x
plot E2 = e2.x
plot separation = abs(p1.x - e2.x)
```

To inspect individual impacts, including two on the same tick, use the hit stream.

```text
on hits
when defined(before) && defined(after)
let removed = max(before - max(after, 0), 0)
sum effective_total = removed
plot damage = removed
mark killed = before > 0 && after <= 0
```

**Language and variables** lists available streams and functions. Each script reads one source. The editor supports numeric and Boolean actor properties, mod-added fields, appearance and binding fields, numeric event paths, camera fields and decoded RNG records. Use the field picker to copy exact keys, including the prefix. Use `on event call_enter` with `args.0.value` for the first numeric argument. There is no general string language, file access, network, arbitrary native code or gameplay simulation.

* `let` computes a value for this sample. `state` remembers the last assignment for this group. Initialise with `coalesce` when appropriate. `when` filters the remaining lines of the sample. Stateful functions update when their line runs.
* Boolean values are 1 and 0. Missing, undefined, non-numeric or non-finite values produce gaps. Arithmetic propagates missing values. Use `defined(x)` to test availability or `coalesce(x, replacement)` to supply a deliberate fallback. Summaries skip undefined values. A blank summary means there were no usable inputs. The exact value of a 64-bit identifier above 2^53 may be lost in numeric expressions.
* Continuous player history resets at missing ticks, scene changes and UID changes. Actor histories follow UIDs. Slot histories can carry across consecutive occupants. A gap clears memory. The event streams advance on observations, so a window on events counts events. Use `rate` on a continuous tick series. The trailing window starts at the first sample in the selection and uses the observed duration until full. A missing input inside a rolling window makes that result undefined.
* `effective` uses enemy HP removed. For example, a 99 hit at 10 HP contributes 10. Hits at 0 HP contribute zero. For the rolling chart, `damage_tick` counts a quiet tick as zero when a player is present and combat coverage exists. Unmeasured hits create a gap. Earlier logs without post-hit HP can use a recorded damage number capped at pre-hit HP. Unattributed or missing observations cannot prove zero damage. Inspect coverage in **Damage, DPS and healing**. The total DPS denominator is the full selected interval at 30 Hz.
* The native index handles expensive joins, event ordering, lifetime detection and evidence. The presets apply formulas to those inputs. For rolls, the index links the first eligible RNG call to damage. The `test` operation uses a probability of 1/bound and combines varying recorded denominators. For transfers, the index establishes surviving prior movement, death and pool identity. The preset tests replacement rank, wander, direction and checkout evidence. Earlier motion proofs, supporting event assignments, the end of a carry chain and the detailed evidence presentation are implemented in Rust. Drops use indexed item lifetimes and source evidence. HUD-only pickup copies are excluded by the item report before its rows reach the editor.
* Scripts run in a background reader. Use **Cancel** to stop a long scan. Direct indexed series are fastest. Broad actor or arbitrary event queries read tick data, and keeping every result for long captures uses memory. Markers and sparse event plots refer to recorded observations. No interpolation is used to generate additional samples. Copying values exports only the defined points of visible series.

### Resource packs

Studio reads the versioned packs in `resource_packs` beside its EXE. Keep their filenames unchanged. The official add-ons have their index digests pinned in Studio. Newly generated custom packs carry a digest in their filename. Replace a damaged file with a fresh copy of the same version.

Self-contained visual recordings need no pack for the artwork. Studio opens the required packs when reading a linked recording or saving a smaller copy. New recordings remain self-contained by default.

1. Open a complete recording with artwork. **Resource packs → Save smaller copy** offers **Vanilla 3.3**, **Vanilla 3.3 + Troll Mod 5.1.2** and discovered mod packs. Install the requested pack or packs to enable the relevant button.
2. Save to a new filename. Keep the original. The completion message and the Resource packs menu on the new log list exactly which packs that file requires. Share the new log, or split it for sharing as usual. Recipients with the Windows essentials ZIP have the four distributed packs in `resource_packs`. Send custom packs separately if the log requires them.
3. To remove the dependency, open the smaller recording and choose **Resource packs → Save self-contained copy**. It verifies each referenced object before producing a new log. Missing or damaged packs cannot be replaced with similar-looking art.

The vanilla pack uses the supplied vanilla data plus image pages baked for one verified vanilla recording. The add-on contains extra shape data from the supplied Troll Mod archive. An identical shape stored under another local symbol number can share a body while the recording keeps its own symbol number. Matching uses SHA-256 and byte comparison. Different imagery, actor sheets absent from the pack, very small shapes, clip timelines, calls, scripts, placements, transforms and gameplay stay in the log. Pack coverage depends on which files and atlas layouts were used. There is no name-based substitution or automatic upload. The game still produces a self-contained artwork log by default.

For command-line conversion use `castle-telemetry-studio-v0.7.1.exe vanilla original.cctlog -o small.cctlog`. Add `--troll` to allow both packs. Use `vanilla small.cctlog --restore -o full.cctlog` to re-embed.

### Hitbox targets and difficulty

Use a fresh recording with `hitboxes=1`. Turn on hitboxes in Display and click a box, or open **View → Hitbox targets**. The panel follows recorded dispatch order. It checks applicable non-spatial gates on observed attacker and target pairs assuming contact. Each row separates gate eligibility from observed damage. The game may have other conditions or callbacks. A missing target check does not establish eligibility, and loops that never dispatch a target-specific check cannot be fully enumerated.

In the supplied vanilla MAIN, the normal melee branch is tried before the airborne branch. The special airborne branch does not directly damage with punch100_3. A negative body height alone does not choose that branch. Jumping, nohit, hitnohit, stomping, grounded status and invincibility timers matter. A hit can move a target without taking away any HP. For an unverified MAIN, observed facts stay visible and comparison with vanilla rules is opt-in. Unknown mod logic and missing fields remain uncertain.

The scene controls below the timeline show **Normal mode**, **Insane mode** or **Mode unknown** from the tick-end root property. Earlier captures may lack the property or the new attack fields. Rebuilding art cannot supply these gameplay observations.

### Navigation, colours and controls

* **Settings → Appearance** offers Midnight, Forest, Plum, Ember, High contrast, Paper, Glacier and Rose. You can edit the panel, window, text, accent, canvas, grid and timeline colours. Layout controls include panel visibility, side swapping, compact spacing, scale and repeat delay. **Settings → Shortcuts** lists assignable commands and display options. **Settings → Sharing** imports or exports a JSON profile. Review mod-specific field names before sharing. Local settings save on normal exit.
* Use **Overlays** for separate line and fill opacity, colours and styles for the camera and attack boxes. Click opaque level art to reveal a recorded placement in the library. Shift-click for the underlying shape. Tags keep their inspection actions. A separate actor or HUD movie may not have a matching entry in the level dictionary.
* Open the **RNG** tab to navigate random calls, matching draws, IDs, parent calls and boundary state. Random calls and generator draws are separate records. Missing IDs leave the relationship unknown.

## Features introduced in 0.6.13


### Playback and overlays

* Open **Overlays** on the toolbar. Select a category, then choose outline and fill independently. Choose solid, dashed or dotted lines, width, spacing, colour and opacity. Available controls depend on the geometry. Camera, melee, projectiles, magic, explosions, fire hazards, BSP, waypoints, height guides and origin have their own settings. Reset restores the default for that category. The guide controls can replace the original artwork with styled geometry. Display checkboxes still control visibility.
* Enable **Display → Attack hitboxes**. Studio draws observed collision tests only on their dispatch ticks. A box describes a spatial test. It does not prove that a character took damage. Unsupported checks are omitted. Existing recordings usually lack the new call data.
* Enable or disable sky, background, foreground, vignettes, HUD, menu layers and the separate player value readout in Display. The compact values use recorded HP and magic. Original HUD artwork needs a matched stage and screen samples. Some native UI and text fields remain unavailable.
* Auto artwork stores reusable shape dictionaries for matched external characters. Studio follows their recorded nested transforms, including rotation, animated shields and death sequences. A replacement root animation no longer inherits a stale physics height when the actor has lost its body clip. The helper preserves visible finishing poses after AI deactivation.
* For an earlier recording, use **Auto artwork** with the matching game `data` folder and save to a new file. Use the same version of the PAKs. English text assignments also require the supported `castle.exe` one directory above `data`. Old recordings cannot acquire missing pickup frames, nested effect transforms, runtime strings or attack arguments.
* Fresh captures record pickup and layered FX display trees. Use `item_drops=1`, `animation_frames=1` and `scenery=1`. Scrub a coin, paint swirl or other animated pickup in both directions. Studio uses measured playheads. No animation clock fills in missing frames.

* For the Painter's brush, switch on **Character sprites**, **Character animations** and **Apply body height**. A fresh artwork pass can read the brush's own frame from older complete actor trees. For spinning weapon drops, record with the new DLL. The rotation is on a child below the old selector. Studio does not synthesise it from the time since a pickup.

### Analysis → Item drops

The default range is the current scene visit. Choose different inclusive endpoints or the whole context. **Present in range** includes carry-ins. **First seen in range** counts each observed lifetime beginning inside the range. Search by type, variant, source, scene, function or UID. Select a tick to inspect a drop. **Copy table** exports the filtered results, identity, first recorded coordinates, source evidence and selected span.

The list covers sampled drops. A missed first sample, a partial world scan, a truncated call chain or an item consumed between snapshots can limit the evidence. First and last observations have no pickup semantics. A confirmed vanilla fly-to-HUD copy is counted separately. A slot may contain many distinct UIDs during a session. Older recorders can split one physical drop across several UIDs when a thrown weapon lands or a pickup blinks. Counts for those logs refer to observed lifetimes. This version follows a confirmed item checkout by its body through selector changes on consecutive ticks. Unknown sources remain unknown. Inspect caller names for modded scripts. Vanilla item labels and selection rules require the captured MAIN fingerprint.

### Recover a recording

If the game stops before finishing, wait for it to exit. Use **Recover log…** on the original `.cctlog`, check the proposed filename and click **Recover copy**. Follow the recovery banner to the last verified tick. The Session tab records the context, scene, timestamp, incomplete tick if known and verified byte boundary. An unsaved buffer can make this earlier than the actual crash. A missing normal-close marker alone cannot establish a crash. The command-line equivalent is `castle-telemetry-studio-v0.7.1.exe recover damaged.cctlog -o recovered.cctlog`.

### Optional paranoid mode

Place `castle-telemetry.ini` beside the plugin DLL. To enable the wider capture, set these values under the existing section and restart the game.

```ini
[telemetry]
paranoid=1
auto_artwork=1
```

Default `paranoid=0` is recommended for normal play. The expanded mode can significantly slow the game and produce very large recordings. It captures reachable VM state, additional contexts, property setter activity, dispatch arguments and returns, RNG and display trees. It can include personal text, player identifiers and mod code. Review your recording before sharing. Storage, CPU budgets, queue pressure and supported VM types still bound coverage. See FORMAT.md for exclusions and evidence flags.

After a normal exit, the matching artwork helper adds an offline SWF action archive to the ready copy. Use **Session → SWF code** to review the movie list and any gaps. To extract it, run `castle-telemetry-studio-v0.7.1.exe export-code run-art.cctlog -o action-files` with a new directory. This exports a JSON index and numbered `.ctactions` files containing original action-bearing tag payloads, including nested frames. Studio never runs them. The raw recording alone contains no such archive. Rebuild it with Auto artwork and matching local files if necessary. Export selection omits the full-session archive. A byte-for-byte split preserves it.

### Performance

The writer buffers gameplay and RNG and flushes every 500 ms by default. `flush_ms` accepts 100–10000 ms. A longer interval increases the possible loss on an unexpected exit. The helper compresses motion sheets and vector data losslessly. Studio reuses decompression buffers and indexes common display and FX rows without constructing all their temporary fields. The complete records remain available at seek time.

## Features introduced in 0.6.12

* **Display → BSP lines** and **Waypoints** are independent. The viewer reads the second `game` frame and paints its marker symbols above the scenery. **Other frame 2 guides** shows additional changed or added artwork. The dotted camera outline stays on top. Older imports missing a definition keep a simple endpoint or location marker.
* **Display → Screen shake** is off initially. It uses the logged camera angle and bottom-centre pivot. The new DLL also saves `shake` and `shake_intensity` when available. No hit counter, random movement or timing model is involved. The camera outline and UI stay steady. A missing angle or a separate ride override disables the effect.
* **Display → Animal orb shadows** is on initially. The shadow uses the matching animal movie's ground layer under the floating body. It follows the recorded root pose.
* The artwork helper reads embedded font outlines and text fields. An authored value such as the laughter in the level6 bubble appears only when the recording places that field. The new plugin also checks visible named text fields for a readable string. Some dynamic substitutions and native fields are unavailable. Some fields may remain empty or show the authored language. The helper recognises the nested button assignment used at the level6 door.
* A new recording can include the map's own display list, including its sibling layers. On a map tick without a placement sample, **Preview map artwork** shows the first authored frame as a clearly marked library preview. Leave this off to show recorded state only. There is no inferred player route.

### Use with an older recording

Open the recording and select **Auto artwork** with the exact game `data` folder used to record it. The matching PAK fingerprints allow Studio to update the embedded symbol libraries. Save to a fresh file. The original always stays intact. An earlier recording cannot acquire map placements that the DLL never recorded. Start a new run with both plugin files to test live map capture.

### Quick test

For the 213044 recording, go to gameplay context 10 and tick 990. Check the text over the wall and the prompt at the gate. Toggle BSP lines and waypoints individually, zoom in on the ground below the orb and switch its shadow off and on. At tick 1109 toggle screen shake, then step forward several frames. For a new run, stay on the map for a few seconds, move between two locations, enter a level and return to the map. Close normally and open the ready recording. Check the map placement count, compare several playheads with the video and try **Fit level** if zoomed in. If Studio says there were no recorded placements, keep the original log and the artwork report.

## Export a selection

1. Open your recording, choose the gameplay context and move to the scene you want.
2. Click **Export selection** in the top bar. The selection begins at the first tick of this scene visit and ends at its last tick.
3. Drag the blue left grip or the orange right grip on the timeline. You can also type tick numbers or seek to a tick and click **Set here** next to the relevant endpoint. Both endpoints are included. Matching endpoints save a single tick. Missing numbers snap to a recorded tick. A selection can cross scenes in the same context.
4. Click **Save selection…** and choose a new `.cctlog` filename. The original stays open. Use **Close** to hide the selection strip. Changing contexts clears the selection.
5. Open the saved file by itself in Studio. **Split for sharing** can split larger excerpts. All split parts are required when opening a split copy.

An excerpt keeps the original tick numbers and timing. It includes the selected gameplay rows, the needed actor baselines, input mappings, RNG state when recoverable, and embedded artwork for the selected scenes and poses. The file can include unused graphics sharing a texture sheet or a scene library. An excerpt from a recording without art also contains no art. Use a matching full artwork recording as the source whenever possible.

This is a derived file. It cannot prove what happened before the left endpoint. An event that needs earlier history, such as a slot inheritance, may need a wider selection to be detected. Use the complete original for verification. The same command is available from a terminal.

```text
castle-telemetry-studio-v0.7.1.exe export-selection run.cctlog 10 4188 4203 -o excerpt.cctlog
```

## What to try

* Click a player's or enemy's label in **Positions** to pause and open the changes at that tick. Search for a property such as `wander`. **All actors** shows other tracked actors in the same simulation order. Hover for the counter time. The order starts at 1 each tick and stays unchanged when filtering. A field that returns to its starting value still has separate rows.
* In **Analysis → Critical hits**, select a scene or use an inclusive tick range. Each player has a roll count, observed crits, expected count, central 95% range and two-sided p-value. The report separates crits on targets at zero HP. Those are still rolls. A call without a verified roll contributes no trial. The reported-by-game count uses the game's explicit critical flag and may differ when evidence is incomplete.
* **Analysis → Damage, DPS and healing** uses actual HP removed from enemies. A hit for 42 on a target with 15 HP earns 15. Further hits at zero earn nothing. The raw credited or displayed total and **Damage at 0 HP** remain available separately. Check coverage when hits cannot be measured.
* **Dropped frames** below the timeline counts recorded ticks skipped in continuous playback or when holding an arrow. The counter includes intentional skips at fast speeds. Manual seeks, repeated redraws and gaps in capture are excluded. Use **Reset counter** before benchmarking a scene at 1×. Changing context clears the counter. This measures Studio playback, not missed game frames or monitor refreshes.
* Leave **Display → Damage numbers** on to see recorded damage, healing, gold and the beefy countdown. Rebuild older embedded art from the matching data files to get value-specific game glyphs and sharper poses. Older copies without the exact glyphs show the recorded amount as text. Missing measurements remain absent. For the **Art library**, select an entry and press ↑ or ↓ to move through the filtered list.
* BSP lines and the camera perimeter sit above the rendered scene. Studio combines colours from nested level placements before drawing each shape. Unavailable effect tiles no longer produce orange rings. The **Entities** tab retains their recorded data.

## Capture options and limits

The default settings under `[telemetry]` enable `intra_tick=1`, `all_attributes=1`, `rng_enabled=1` and `combat=1`. For fewer change rows, choose `all_attributes=0` and put direct fields in `properties=`. That list also controls fast snapshot fields. Keep the coordinates and health entries. Set `intra_tick=0` and restart for snapshot-only capture. Changes can increase recording size and CPU cost.

The new observer reads changed direct properties of identified actors during a gameplay tick, including custom mod fields. It checks both identity and allocation after each assignment. It cannot guarantee coverage before identification, inside nested arrays or other objects, for local variables, or when the engine bypasses the observed setter. A partial trace warning means the rows may be incomplete. Older recordings do not contain this order. No PAK or script edits are needed.

The roll test follows the supplied vanilla MAIN. Its assumed independent chance is 1 divided by `weapon_critical` on each verified roll. One rate uses a binomial test. Multiple rates use the convolution of the per-rate binomials, a Poisson binomial test. The two-sided probability sums outcomes no more probable than the observed count. A p-value below 0.05 is flagged as unusual. Repeated searches through scenes or players increase the chance of such flags. This is descriptive and cannot establish cheating. Modified scripts can change the rule.

The plugin skips recording if free space is unavailable or below 1 GiB plus 8 MiB for closing the file. It checks the recording volume during play. If space runs low, it stops capture for the rest of the session, drains buffered data and skips the artwork helper. Studio warns when the recorded stop reason is `low_disk_space`. The helper checks space for the artwork copy separately. Free space can change between checks.

There is no configured recording duration or total file size cutoff. The timeline, frame index, slot and attribute histories, combat rows and analysis instances grow with the recording. Very long runs still require memory and disk space. Per-record validation, per-tick capture budgets and format constraints still apply.

## Version 0.6.9

## Art library

Open **Positions → Art library**. The panel docks on the right. Drag its left edge to resize it. The preview stays above the list. Select **Sprites** for movie clips or **Shapes** for individual pieces of vector art. You can search by name or numeric ID, including unnamed objects.

| Control | Effect |
| --- | --- |
| **Symbols** | Lists the definitions embedded for this scene. Uncheck one to hide all its uses in the world. |
| **Placements** | Lists the objects the recorder saw on the selected tick, in hierarchy order. Uncheck a row to hide just that placement and its children. Hover over it for depth, parent and coordinates. |
| **Show matches**, **Hide matches** | Change the rows matching your search and type filter in this tab. |
| **Reset visibility** | Clear the current scene’s symbol and placement filters. Recorded visibility still applies. |
| **First**, **Prev**, **Play** or **Pause**, **Next** | Control the selected artwork independently. Scrub the frame bar, change speed or turn off **Loop** to stop at the last frame. |

Click a row to keep its preview selected. Static shapes each have their own row and preview. If a single-frame container has a moving child, the selector above the preview lets you inspect that child inside its parent. A preview can show art that was hidden during play. Preview controls never alter the recording, its playhead or the game. Filters reset on scene change or file open.

**Level artwork** is on by default. **Display → Entity labels** controls text separately for each category. Uncheck **Animal orbs**, for example, to keep their sprites visible without names. The master **Labels** switch can still hide all labels.

## Recording the scene

A fresh recording with the matching plugin and helper gives the most complete data. Quit normally and leave the active mod installed until the artwork copy appears in `CastleCrashers\telemetry-logs\ready`. Open the file ending in `-art.cctlog`. Keep `scenery=1` and `auto_artwork=1`. No game scripts or PAKs need to change.

The plugin samples the level display list on each simulation tick. Each shape instance has its own transform and order. A clip can hide its descendants. The helper embeds reusable shape and sprite definitions from the matching PAK, including background siblings when available. Studio draws the visible leaves in the recorded tree. It does not advance scenery by elapsed time, assume that a pickup is present or manufacture missing bomb impacts.

Earlier captures can have a limited art list, a single image, or just named direct clips. A new artwork copy can add definitions from matching files. It cannot add unrecorded placements, hidden states, camera positions or playheads. A missing or incomplete tree leaves a gap. A missing picture alone is never evidence that an object was absent in the game.

The placement reader is experimental. Check the first new recording against the game before relying on it. Some external sky movies, bitmap fills, masks, text, colour effects and objects loaded from other PAKs can be missing or look different.




Close the game. Move only older Castle Telemetry DLLs and artwork helpers out of `CastleCrashers\plugins`. Copy the two files inside the new `plugins` folder into the existing folder. Keep your loader, ping fix, recordings and existing INI. Run Studio separately. Exit the game normally and open the new artwork copy when the helper finishes.

`role_evidence=1`, `combat=1` and `scenery=1` are enabled by default with existing settings. Leave `all_attributes=1` enabled for analysis. Each new group can be disabled independently. Renamed script functions, custom selectors and recording budgets may limit measurements. Test on a short offline run first.

The 0.6.6 recorder tracks independently animated projectile selectors, projectile impacts and additional pooled effects. Use `projectile_impacts=0` or `other_fx=0` in the existing INI to disable those groups. The recorder verifies a displayed child before reading its frame and does not invoke ActionScript or edit game assets. See [the acceptance checks](docs/TESTING.md) for a short test.

For Studio 0.6.9, see [body height and animation playback](docs/ANIMATION.md) for the controls, frame selection and optional unnamed clip readings.

For the 0.5.0 additions, see [actor attributes, targeting rules, weapon stats, frames and pickups](docs/ATTRIBUTES.md). The recording adds optional fields and property changes to the existing container.

A 32-bit Windows plugin (also usable as a standalone `dinput8.dll` proxy) that observes Castle Crashers' native ActionScript runtime and writes one local compressed `.cctlog` containing gameplay and RNG streams. It reads gameplay properties directly; it does not modify MAIN, PAKs, scripts, entity values, reference counts, or the on-disk executable. It installs eight in-memory native detours by default (three gameplay, three RNG, one Key dispatcher, one process-exit tail) and calls the original functions with their original arguments.

**Build `effects-inputs-1` ships with Studio 0.6.9.** With
`castle-telemetry-art-v0.6.9.exe` beside the DLL, the writer records PAK fingerprints
for scene and character candidates and starts the helper after closing the original on normal
exit. The helper reads local PAKs and embeds animated characters, scenes and geometry into a
separate file in `telemetry-logs/ready`. No helper is needed for raw capture.
An optional `auto_artwork=0` in the INI disables this integration. File lookup runs on the writer thread. Rendering never occurs in game code. See
[artwork](docs/ARTWORK.md) and [installation](INSTALL_GAME_FOLDER.txt).

The startup fix from 0.2.1 and existing camera, entity, input and RNG paths
remain enabled. See [entity and input evidence](docs/ENTITY_INPUT.md),
[container format](docs/COMPACT_FORMAT.md) and [camera evidence](docs/CAMERA.md).
A live Windows acceptance test of this build is still pending.

**Startup fix, 2026-12-05:** the supplied cc-plugins loader requires `plugin_init`; the previous DLL lacked it and could be unloaded while its startup thread was running. This build retains the corrected initialization/shutdown ABI and starts its worker only after pinning the module. The user subsequently confirmed launch and supplied a successful capture. See [loader evidence and fix](docs/LOADER_FIX.md).

## Effects and enemy bodies in 0.6.6

Under `[telemetry]`, `boomerang_trails`, `explosions` and `enemy_parts` default to 1 even when absent from an older INI. The first two enable separate visual entities in the existing FX scan. With `animation_frames=1`, `enemy_parts` records supported moving children of an enemy's body. With `unnamed_frames=1`, the observer can also measure the nested escape prompt. The helper uses those samples after normal close. See [the format guide](docs/COMPACT_FORMAT.md) for the fields and [testing notes](docs/TESTING.md) for acceptance checks.

## Capture changes

The FX pass records live projectile bodies, their motion and available explicit rotation. The default marker policy is described in [the capture format](docs/COMPACT_FORMAT.md). Use `projectiles=0` to disable shot sampling or `auxiliary_ticks=1` to retain all root boundary records. These INI options take effect on the next launch. Existing INIs inherit the new defaults.

## Files

- `plugins/castle-telemetry-v0.6.9.dll`: the same DLL, already named for an existing plugin loader; place it beside the ping-fix plugin. Keep the existing root `dinput8.dll`.
- `bin/dinput8.dll`: compiled x86 DLL for a standalone proxy installation; Windows 10/11 with the Universal CRT recommended. The C++ runtime is linked statically.
- `src/`: complete implementation, including guarded reads, profile, observer, writer and input proxy.
- `castle-telemetry.ini`: editable property/function allowlists and limits.
- `tools/validate_log.py`: Python 3 gameplay-log completeness/milestone checker.
- `tools/rng_log.py`: reconstructs RNG state, checks native outputs and prints `random(n)` calls. Both readers use the standard library only; Python is not needed for capture.
- `bin/proxy_smoke.exe`: optional Windows input-forwarding or `--plugin` initialization test, source in `tools/`.
- `docs/RESEARCH.md`, `docs/TESTING.md`, `docs/LOG_FORMAT.md`: evidence, tests and limitations.
- `docs/profile.json`: exact RVAs, runtime byte guards and relocation masks.
- `bin/dinput8.dll.debug` and `bin/dinput8.map`: debug information for the shipped build.

## Supported executable

The DLL requires this exact file hash, regardless of the executable's filename:

```text
SHA256 c3c9e0aa7a59dc390841c80c63f894719a8618d6ac4cd786ea84c148eac2f75e
PE32 i386; preferred base 0x00400000; SizeOfImage 0x0048d000
PE timestamp 0x6a4d42bf
```

This is the supplied `castle(5).exe`. The PE timestamp is a header value, not independent proof of a release date. Other builds fail closed and produce a diagnostic log. The logger waits up to 120 seconds for the executable's packed code to become available, then checks 28 code/data regions before installing hooks. ASLR is supported using RVAs and masks for relocated immediates. There is no "force unknown build" option.

MAIN's hash is **not** an activation requirement: modified PAKs are allowed. The default property/function names must still exist in the scripts being used.

## Load and capture

1. Exit the game. Confirm its executable hash with `Get-FileHash 'C:\path\castle.exe' -Algorithm SHA256` in PowerShell.
2. With your existing plugin loader, copy `plugins/castle-telemetry-v0.6.9.dll` and, for automatic artwork, `plugins/castle-telemetry-art-v0.6.9.exe` from the Windows package into the game's `plugins` folder alongside the ping-fix DLL. The INI is optional: built-in defaults work without it. Keep an existing INI if present. **Keep the existing `dinput8.dll` beside `castle.exe`; do not replace it.** The supplied loader's ABI and a successful user capture have been verified; retest after replacing the DLL with this new build. For a standalone installation without a loader, use `bin/dinput8.dll` beside the EXE instead; it starts telemetry on the first successful `DirectInput8Create`. Install only one telemetry DLL; no proxy chaining or manual mapping is implemented. A generic `LoadLibrary` injector must additionally call the documented `plugin_init` export; DLL attach alone no longer starts telemetry.
3. Launch the game normally through Steam. An old `telemetry-logs\STOP` file has no effect on this build.
4. A single `.cctlog` file is created in `telemetry-logs` beside the running executable. For your installation this is `C:\Program Files (x86)\Steam\steamapps\common\CastleCrashers\telemetry-logs`. The EXE location is detected automatically, even when the DLL is in `plugins`; there is no AppData fallback.
5. Enter a level, move, take/deal damage, and trigger additional enemy spawns. Allow a few seconds for incremental name indexing.
6. Quit the game normally. The worker drains accepted records, writes the RNG End and JSONL `stopped` records, and closes the combined file before allowing the native exit to continue. The exit wait is capped at three seconds; a stalled writer can leave a partial tail. Crash recovery is not implemented. The DLL stays pinned until process exit; do not hot-unload it.
7. After the artwork helper finishes, look for `telemetry-logs/ready/*-art.cctlog` and its matching text report. Keep the original for retries. Open the `.cctlog` in **Castle Telemetry Studio**, or run `castle-telemetry-studio-v0.6.9.exe inspect FILE.cctlog`. A normal exit should include `normal_close: true` and, with RNG enabled and complete, `rng_clean: true`. For the older Python diagnostics, use Studio's **Export original streams…** or `castle-telemetry-studio-v0.6.9.exe extract FILE.cctlog --output NEW_FOLDER`, then run `python tools/validate_log.py NEW_FOLDER/session.jsonl --require-milestone` and `python tools/rng_log.py NEW_FOLDER/session.rng --require-complete`. Share the single combined file (or all its split parts) for diagnosis.

A milestone result requires numeric player and enemy `x`, `y`, `health`, a nonzero enemy UID, and a paired six-argument `f_Damage` entry/return. It does not prove correct cadence, all entity lifetimes, or absence of observer overhead. Follow [TESTING.md](docs/TESTING.md) for those checks.

Each `tick_end` includes `scene` (the loaded/requested asset basename), `scene_status` (`loading`, `loaded` or `unknown`) and `scene_id`. `scene_state` retains the full script path and transition evidence. During loading the name is the destination, not proof that the destination is already active. The name comes from the observed SWF path; it is not an independently inspected PAK filename. No INI change is needed.

The binary RNG stream records every profiled raw draw rather than spending the selected AS-call budget on RNG. Complete 624-word checkpoints and deterministic reconstruction support state queries between checkpoints. Calls outside an observed tick remain unscoped. Bounded queues, batched writes and binary encoding limit work, but no zero-overhead claim is made. See [RNG.md](docs/RNG.md) for optional `rng_enabled=0` timing comparisons and reader commands. Both streams are now compressed by the worker. See [format details](docs/COMPACT_FORMAT.md).

To uninstall, close the game and remove this package's DLL, optional companion and INI from the game directory. Existing logs remain. No game assets need restoring.

## Build

Keep `castle-telemetry-studio` alongside this source folder. The build uses its Cargo package version and Windows resource template. Only the versioned plugin goes in the game’s existing `plugins` folder alongside the versioned helper. Move older telemetry versions out before installing it.

The supplied build used [LLVM-MinGW](https://github.com/mstorsjo/llvm-mingw) release `20261202`, UCRT, Clang 23.1.7, target `i686-w64-mingw32`. MinHook 1.3.4 and Zstandard 1.5.7 are vendored. No game SDK, decompiler, decrypted assets or unpacker is needed to build the DLL.

Linux:

```bash
LLVM_MINGW=/absolute/path/to/llvm-mingw ./build.sh
```

Windows PowerShell, using the Windows LLVM-MinGW distribution:

```powershell
.\build.ps1 -LlvmMingw C:\Tools\llvm-mingw
```

Windows PowerShell build and Windows smoke execution have not been run here. The Linux cross-build has. Do not switch the target to x86_64: the observed process, object pointers and hooks are 32-bit. Plain MinGW GCC is not a drop-in substitute because `safe_read.c` uses Microsoft's SEH syntax; LLVM-MinGW enables it with `-fms-extensions`.

Offline tests:

```bash
g++ -std=c++17 -O2 -pthread tests/core_test.cpp -o build/core_test
./build/core_test
g++ -std=c++17 -O2 tests/scene_test.cpp -o build/scene_test
./build/scene_test
g++ -std=c++17 -O2 -pthread tests/rng_core_test.cpp -o build/rng_core_test
./build/rng_core_test
python3 -m unittest discover -s tests -p 'test_*.py'
```

The optional `tools/emulate_native.py` additionally needs `pefile`, `unicorn`, the exact supplied EXE, and its unpacked `.text` bytes at the preferred base. Those copyrighted game bytes are not included. See the research report for the evidence and reproduction scope.

`tools/emulate_rng_hooks.py` executes the compiled RNG hooks and supplied native routines together, including scoped calls. Its synthetic Windows/TLS/I/O setup is documented in [RNG.md](docs/RNG.md); it is not a live game test.

`tools/emulate_loader.py` exercises the supplied cc-plugins loader against the compiled DLL with stubbed OS APIs. The exact loader file is required locally and is not redistributed. Reproduction instructions are in [LOADER_FIX.md](docs/LOADER_FIX.md).

`tools/emulate_shutdown.py` executes the compiled shutdown hook and the supplied game's exit tail at two bases. It checks completion signaling, bounded waits, failure paths, exit-code forwarding and cdecl stack/register preservation. Its worker, waits and hook installation are stubbed; see [NORMAL_EXIT.md](docs/NORMAL_EXIT.md) for scope and local acceptance steps.

## Extending the first implementation

Edit `properties` (up to 16 direct dynamic properties), `trace_functions` (up to 16 dispatch names), and `world_path` in the INI, then restart. For example, add an enemy state or attack timer to `properties`. Dotted property expressions and recursive arrays are not implemented. Built-in rendering properties such as `_x` require native getter-specific decoding; use the confirmed logical `x` and `y` fields.

`trace_all=1` observes names that pass through MovieClip/Scene `CallMethod`, within the call budget. It is a short diagnostic mode and can generate large logs. Other native classes' call methods, raw property assignments, inline opcode execution and arbitrary local registers are not automatically traced by this hook. The documented dispatcher/opcode/register interfaces provide the next extension points without script edits.

This is local observation infrastructure only. The DLL contains no detection rules, network transport or tamper protection. The separate Studio application supplies the first position/timeline viewer. Logs must not be treated as trustworthy anti-cheat attestations yet.

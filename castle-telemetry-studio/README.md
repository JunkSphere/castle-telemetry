# Castle Telemetry Studio

Open a Castle Crashers recording to inspect actors, graph their values and export clips.

[Full feature list](../FEATURES.md) · [Installation and controls](../START_HERE.md) · [Build instructions](../BUILDING.md) · [Log format](FORMAT.md)

## Analysis

To review hits on enemies that have already lost all their health, choose **Analysis → Overjuggle**. In Studio 0.9.9, this report was called **Damage at 0 HP**. The report and its custom analysis preset still use the same calculations. The **At 0 HP** total excludes the finishing hit.

### Graphs and custom analysis

Open **Analysis → Graphs** for health. Choose **Rolling DPS** for the trailing second of effective damage, or search for a recorded field under **Choose field**. Use the legend to hide individual series. Hover for the underlying values, click to seek and use **Copy values** for tab-separated data. For a single enemy, select its tag, choose whether to follow its ID or slot and click **Graph** beside a numeric field in **Inspect**. Analysis starts on **Entire recording**. Switch to **Tick range** for inclusive endpoints or **Current scene** for the visit under the playhead. The recording tab keeps that choice across reports. Graphs and custom analysis refresh when the range settles.

**Analysis → Custom analysis** opens the formula editor. Where available, **Show / edit code** opens an example in the editor. Use **Restore draft** to recover your custom script. Editing a copy leaves the shipped preset intact. The detailed panels still provide navigation and extra evidence. Scripts evaluate each selected timeline independently. Save and open plain text `.ctcalc` files to exchange formulas. Use **Run** after opening a file or editing code.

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

## Inspect any recorded entity attribute

Click a marker, a label or a row in **Entities → Values**. In **E1  #40**, E1 is enemy slot 1 and 40 is the recorded UID. **Follow enemy** tracks that ID. **Follow slot** tracks the slot within the same role and ActionScript context, including across scene changes in that context. A new file or context clears the selection. The chosen mode is remembered. Following a slot or ID affects Inspect, row highlighting and the outline on the map. Camera following is independent.

- **Previous ID** seeks to the preceding occupant's final observed tick. **First tick** seeks to the start of the current occupation. **Next ID** seeks to the next occupant's first observed tick. This history is indexed at open and works when seeking backwards.
- **Compare with** reads the previous occupant's last sample and its own appearance and input mapping. A row like `3951 → 4000` shows the previous and current readings. `= 7` means both display values are 7. **Only matching values** shows equal, readable values. Hover a value to compare its underlying records, including types and raw bits where present. Use **First tick** to check the handover before later gameplay changes the values.
- Slot state can persist when the game reuses a slot. Equal readings also occur when two entities share a default. Studio reports observations without inferring why values match. A handover requires an observed change of UID. Missing samples, anonymous UIDs and unobserved transitions limit what can be inferred. In a gap, no readings are substituted. An object with no UID can still be inspected at that tick or followed by a known slot.
- Inspect includes captured properties, custom fields, appearance, button codes and entity record metadata. The checkboxes add values to labels and the table. HP and Max HP are on by default. The numbers come from the recording without health-bar clipping. Missing data is marked by a dash or the capture status. Hover a value in Inspect for its recorded representation.
- **Entities → Values** lists enemies first. Search by role, slot label or UID. **All attributes** temporarily includes every column. Scroll horizontally to see more columns and hover shortened cells for their full text. Enable **Inactive objects** under Display to include inactive entities in Positions and Entities.
- To keep labels legible, the map shows up to four extra attributes per entity, prioritises the selection and suppresses overlapping cards when necessary. Use the table or Inspect for full values. Pinning an attribute cannot recover a field absent from the recording.

## Recording presets

Setup selects **Log** by default. You can change the preset in **File → Recording settings (INI)**. Save the INI and restart the game for changes to take effect.

| Preset | What it keeps |
| --- | --- |
| Log (`.cctlog`) | Detailed actor data, RNG draws and the order of observed property changes within each tick. |
| Demo (`.cctdemo`) | Combat, selected actor fields and individual event timestamps. Skips RNG draws and ordered property changes. |
| Reduced Demo (`.cctdemo`) | Demo data with some drawing, call, camera and player-name timestamps omitted. Retains tick timing, call durations and timestamps for inputs, sounds and actors. |

## Share a recording

For a smaller playback copy, open a finished Log and choose **Export → Save as Demo…** or **Save as Reduced Demo…**. Both choices also work on a tick range under **Export selection**. Keep the original Log for analysis. To preserve all recorded data, use **Save compressed copy…**.

**Export → Save with maximum compression…** can shrink a complete Log or an exported Log selection. Studio preserves all recorded data and checks that the original streams can be restored exactly. Allow extra time and memory for large Logs. **Use Studio 0.9.9 or newer to open the copy.** Keep the original for anyone using an older version.

For a complete Log with recorded scripts, choose **Export → Save with linked code…**. Studio uses maximum compression and keeps the linked copy only if it is smaller than the ordinary compressed copy. For a clip, choose **Export selection → Save with linked code…**.

Choose an installed pack under **Mod** for Analysis and optional linked exports. Studio remembers your choice locally for Logs with the same set of movie names and PAK fingerprints, regardless of row order or duplicates. It ignores the choice if the pack is missing. **Auto-detect mod** forgets it. **Embedded MAIN** and **Recorded only** create no new links.

Studio checks MAIN and level scripts against mod and Vanilla playback packs. It keeps the full block unless it can verify that a reference or patch saves space and restores the exact script.

Use Studio 1.0.0 or newer for mod links and 0.9.9 or newer for Vanilla links. Recipients without the matching playback packs can still play the Log but cannot read the linked scripts. To avoid adding links, choose **Save with maximum compression…** or **Save selection**. Keep the original Log. Linked copies can still contain private mod code.

```powershell
.\castle-telemetry-studio.exe compress "selection.cctlog" --max-compression -o "selection-small.cctlog"
.\castle-telemetry-studio.exe compress "run.cctlog" --link-code --max-compression -o "run-linked.cctlog"
.\castle-telemetry-studio.exe export-selection "run.cctlog" 2 100 500 --link-code -o "clip-linked.cctlog"
```

The `compress` command also accepts `--link-code` without `--max-compression` for standard compression. For a selection, replace the context and tick range with your own. For either command, use `--link-code --mod "Troll Mod 5.1.2"` with the exact installed label, or omit `--mod` for automatic detection.

When the playback packs supply all the artwork, send the original `.cctlog` to anyone with matching packs. The local artwork cache stays on your computer. If Studio used extra game files, share the copy it created after you checked the PAK hashes. See [loading artwork](../START_HERE.md#loading-artwork) for the available choices.

Open a complete Log or Demo and choose **Export → Split for sharing…**. The default is **20 MiB** (20,971,520 bytes). Type or paste a custom limit in MiB, for example `19.5`. Existing custom limits retain their exact byte count. Studio shows the number of parts before you choose a folder. Each part includes its header within the limit. Studio remembers the limit and saves the parts in a new `telemetry-parts-…` folder. The command-line `--limit` still takes bytes.

Send **all** `.cctpart` files. The recipient puts them together in one folder and opens any part. The viewer validates each payload and the reconstructed file hash, then reads across the parts without making a second full-size copy. Names must retain the `.cctpart` extension. Studio 0.9.7 and later accept identical copies of a part. Missing, conflicting or damaged parts produce an error. Parts are not independently playable.

To split an already split session again, use the `join` command to reconstruct a `.cctlog` first. The GUI's **Export original streams…** writes lossless JSONL/RNG streams into a new directory for existing diagnostic tools. It does not overwrite files. Keep source recordings if a share/export operation fails.

## Command-line tools

On Windows, replace `./castle-telemetry-studio` with `castle-telemetry-studio.exe` for an installed copy or `castle-telemetry-studio-v1.0.4.exe` for the portable ZIP. Paths with spaces need quotes. Output files/directories must not already exist.

```bash
./castle-telemetry-studio recording.cctlog
./castle-telemetry-studio auto-art recording.cctlog --data "CastleCrashers/data" -o recording-art.cctlog
./castle-telemetry-studio compact recording.cctlog -o smaller.cctlog
./castle-telemetry-studio inspect recording.cctlog
./castle-telemetry-studio tick recording.cctlog --context 10 --tick 900
./castle-telemetry-studio save-demo recording.cctlog -o playback.cctdemo
./castle-telemetry-studio save-demo recording.cctlog --compact-timing -o reduced.cctdemo
./castle-telemetry-studio split recording.cctlog --output shared-parts --limit 20971520
./castle-telemetry-studio join shared-parts/session-00001-of-00003.cctpart --output restored.cctlog
./castle-telemetry-studio extract-playback recording.cctlog -o recording-playback.cctlog
./castle-telemetry-studio extract recording.cctlog --output original-streams
```

`extract-playback` creates a standard Log or Demo with independently readable blocks for local use. It preserves all streams and any links to external resources. Use the original recording type for the output extension. The separate `extract` command exports raw streams for diagnostic tools.

## Development

Run the commands in [BUILDING.md](../BUILDING.md) to generate the example sessions and run the tests.

# Second live capture — modded game

Source: `telemetry-20261205T161034-7208-186810975222.jsonl`, produced by scene-state-1. The user confirmed this run used a mod, and that both `map` and `mapsoulfly` are world-map scenes. This capture predates RNG instrumentation.

The gameplay validator finds the original milestone again: 1,370 complete player records, 10,877 complete enemy records, and 123 paired `f_Damage` calls with readable arguments/results (82 six-argument calls, 41 three-argument calls). There are 16,431 total entity records, 220 selected call pairs, 43 identity events, 5,361 tick begins across contexts, 2,198 gameplay snapshots and 77 scene-evidence events. Complete record counts include repeated observations; they are not counts of distinct players/enemies.

The last stats record has zero drops, copy faults, thread skips, context overflow and file errors, but **42 unscoped advances**. Gameplay context 10 has median tick interval 33.341 ms (approximately 29.993 Hz). Maximum measured snapshot work is 1.1498 ms; it excludes other callback and writer work and is not a total-overhead measurement. There is no clean stopped marker, so the last buffered records may be absent.

All 2,198 snapshots have `location:"unknown"`. The 77 scene events report 59 unresolved loading-function references, 15 unavailable loader flags and 3 indexing states. This exposes a logger bug: the raw live references use callable tag 0x4000, which the previous type check rejected despite readable pointers. The new build accepts the independently verified tag and records the path basename directly. See SCENE_STATE.md for native bytes, path evidence and transition limits.

This log confirms continuing native gameplay observation with the mod. It does not validate the new RNG feature, complete tick coverage, every pooled-enemy lifecycle, or the corrected scene-status output. Those require the next paired JSONL/RNG capture.

# First successful user capture — 2026-12-05

Source: `telemetry-20261205T112443-4356-15300544230.jsonl`, build `loader-fix-1`, entry mode `cc_plugins`, normal capture. The user reported successful launch and no noticeable performance impact. The JSONL provides the first live evidence for the initial telemetry milestone.

| Check | Observed evidence |
| --- | --- |
| Startup | All 15 checkpoints reached, including hook installation and observer enable |
| Player state | 1,270 records with numeric x/y/health for active player 1; health ranged from 1,054 to 1,066 |
| Enemy state | 5,068 records with numeric x/y/health and nonzero telemetry IDs; 17 observed enemy IDs |
| ActionScript calls | 138 paired `f_Damage` calls with readable supplied arguments and undefined returns: 112 six-argument calls and 26 three-argument calls |
| Spawn observation | 17 `f_NewEnemy` and 17 `f_InsertEnemy` entries, all paired with returns; 17 identity events |
| Gameplay-root cadence | Context 10 median root-dispatch interval 33.3458 ms, approximately 29.989 Hz |
| Snapshot cost | Median 0.15705 ms; maximum 0.4297 ms across 1,966 snapshots |
| Error counters | All recorded counters for queue drops, read faults, thread skips, context overflow, unscoped advances and file errors were zero |
| Structural validation | No malformed JSON, sequence errors or unpaired calls in the received log; milestone checker passed |

The shorter damage calls are legitimate observations of the supplied argument list, not failed reads. All 138 returned a readable AS undefined value. The validator retains its original six-argument milestone requirement and now reports complete pairs by actual argument count separately.

Inactive player slots 2–4 had no health property. One inactive/initializing player-1 record and 12 early empty player records also lacked complete state. Missing values were preserved instead of being replaced with zero.

Snapshot flags were zero for 1,279 records, world-unavailable for 674, name-indexing plus world-unavailable for 12, and world/enemy-count unavailable for one. These gaps occurred outside or around the observed combat-world interval; the old log cannot distinguish a map, loading screen or another scene. Non-game root contexts generated `context_without_game_world` diagnostics. There were no recorded cap/budget/queue-loss flags.

There is no clean `stopped` record. Process exit or a capture copied while still running can leave the final buffered data absent; zero counters in the received log do not prove an intact tail. That historical build required a STOP-file capture for its completeness check; auto-stop-1 now requests the final drain on normal exit (see NORMAL_EXIT.md).

Measured snapshot cost excludes the separate call hooks, name indexing and writer. The user's smooth experience and these counters support practical usability in this run, not a measured zero-performance-impact claim. The log supports a roughly 30 Hz observed gameplay boundary in this run; rendering independence, pause semantics, value agreement with video and pooled-identity correctness across every mod still need testing.

The new scene-state-1 labels are not present in this source and are not claimed as live-validated by it.

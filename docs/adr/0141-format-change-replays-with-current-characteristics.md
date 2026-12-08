# 0141. Format changes replay loads with the current channel characteristics

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-07
- **Deciders:** franky (M4-I4b review disposition, card t_d0d66944)
- **Related:** ADRs 0111, 0119, 0122, 0123, 0138; D-050; PLAN §2.14
- **Supersedes:** ADR 0138's M4-I4 retain-load-characteristics rule only

## Context

Main's D-050 fix tells a graphic the actual channel geometry and rate. M4 retains its bus
actor and instance journals across settings-driven restarts. Keeping load-time characteristics
when the new page has a different format recreates the quarter-frame UHD defect. A load already
in flight during a failed attempt can likewise retain the attempted format after rollback.

ADR 0141 was free in `git ls-tree -r` over every fetched remote branch on 2026-12-07; the
highest occupied number was 0140. No reserved number was reused.

## Decision

1. **Re-issue, do not refuse or clear.** Before each manager launch, the bus acknowledges
   `set_format(spec.format)`. Every retained program and cue instance's next snapshot re-issues
   its `load` with that page's current `renderCharacteristics`. Keep instance id, generation,
   origin, load sequence/timestamp, data, action journal, results and checkpoint unchanged.
   Pending barrier-backlog loads are rebound too. A same-format launch is a no-op.
2. **Rollback rebinds again.** Launching the old spec after failure applies the old
   characteristics to every retained instance, including loads that reached the bus during
   the attempted launch. Subsequent loads use the restored format. The running sender stays
   absent until launch succeeds; a double failure still reports no running channel.
3. **Journal the format boundary.** Append a `kind: format` on-air record carrying the channel
   and characteristics, ordered with loads/actions on the same bus actor. The reader updates
   that channel's currently live instances without resetting their histories or checkpoints.
   Later loads carry the current characteristics normally. This preserves the decision across
   engine shutdown/cold recovery, not just the next renderer registration. Existing records
   remain readable; older binaries cannot read the new record kind. Do not downgrade an
   on-air journal containing these records without a separate migration/backup procedure.
4. **Recheck the running gate for creation/advancement at playout dispatch**, including
   edit side effects and delayed completions that bypass public operation checks. A retained
   bus is not proof of a running channel: Load/Play/Next/Update remain gated. Removal-only
   `Dispose` must still reach a retained bus while stopped, so OUT fallback and cue deletion
   remove instances before restart can replay them. Commands already crossing the dispatch
   boundary remain journalled, and decisions 1–3 correct their loads during restart/rollback.
   Cue-elsewhere and show-switch cleanup also dispatch Dispose during restart; CLEAR ALL
   disposes retained non-running layers and reports a missing retained bus as failed instead
   of silently skipping it.
5. **Construct adds with the spec format.** `Manager::add` uses `add_channel_with_format`;
   launch's acknowledged setter still covers retained actors, restart and rollback.
6. **Keep timing logs compatible.** The program's stats literal and arguments return exactly
   to main's shape. Preview counters use a separate `preview stats` line only while a preview
   browser exists, appended to the same buffer/write as stats and pump triggers. No pump,
   begin-frame, paint, scheduling or timing-policy code changes.

## Verification

- The merge's UHD25 → HD50 process test was RED expecting HD50 for the retained layer, then
  GREEN. New loads, initial/respawned outputs and both renderer Configure messages stay checked.
- A held/failing HD50 output launch accepts an in-flight raw bus load; after rollback the
  restored page snapshot and disk journal both contain UHD25 characteristics for all instances.
  This was RED on the merge. Pure-state coverage includes the cue slot and unchanged history.
- I6 review correction: the retained-bus OUT fallback probe and cue-deletion regression were
  RED with the unconditional running gate, then GREEN with removal-only Dispose allowed.
  Both assert the removed instance/cue stays absent after the running gate reopens. Deferred
  live-update remains a control: advancement is still gated while restarting.
- The scripts test formats the production Rust log literals against a synthetic fixture and
  applies the real s1a, d043 and pump-triggers regex definitions. It was RED on the merged
  stats suffix and prints MATCH for both main and M4 shapes after the fix. No regex is relaxed.
- Local real-CEF/process gates are functional checks, not reference-mini timing acceptance.

## Rollback

Revert the M4-I4b fix commit with a normal follow-up commit on the feature branch. Do not
rewrite history. For runtime downgrade, keep journals with `format` records backed up and use
a compatible reader; never discard on-air records to make an older build start. Merging,
release and deployment remain Caleb's approval boundaries.

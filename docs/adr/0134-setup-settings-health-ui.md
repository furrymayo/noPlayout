# 0134. Output Setup, Settings drafts and Health presentation

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-07
- **Deciders:** franky (card t_d0d66944, M4 UI round, package U3; UI plan §3 U3 and common-ui overrides)
- **Related:** UI.md rev 4 §0, §1/§1.5, §4/§4.1, §6; D-010/D-031/D-035/D-045/D-054; ADRs 0108, 0115, 0128–0131; pending ADRs 0136/0137

## Context

U3 consumes U0's settings, playout and Health store slices, hash routes, client, dialog queue,
wording and tokens. The engine is the authority; no separate UI playout state is introduced.
The approved rev-3 wizard/Settings pages and rev-4 NDI-only wizard, Health and outcome pages
are the layout sources. Usopp's M4 wording pass supplies text absent from UI.md; remaining
proposals are explicitly marked in the wording modules and their review snapshots.

## Decision

1. The wizard has Format → Channels → Outputs → Test over one document draft. Names, source
   names and output-enabled validation gate Next. The eight formats live in one table. The
   channel slot is stable, channel 1 cannot be removed, at most four channels can be added.
   NDI controls remain editable with no runtime. Source names follow channel renames until
   explicitly edited; null fill type uses each mode's default (Separate = Shaped).
2. Leaving Outputs applies one PUT with the captured If-Match revision, before Test so that
   the actual configured outputs can be tested. Skip applies the untouched initial document
   once to create last-good. Finish stops every test pattern this wizard started and opens
   Playout. Successful starts are tracked separately so a failure on another channel does
   not strand a partial start; unmount also attempts cleanup. Apply-before-Test is the
   necessary deviation from rev-3's “Finish applies” note, marked for wording review.
3. Settings keeps one local draft across all seven sections. It snapshots the Svelte store
   into raw immutable document values (structuredClone cannot clone Svelte proxies). Edits
   replace the draft, never mutate the authoritative store. Apply sends one document with
   If-Match; only a 200 reaches the commit point. Failed follow-up reads are not labelled a
   failed commit. Discard reloads the latest shared snapshot. A 409 offers reload/keep:
   re-read, then reapply changed leaves and channel changes by slot id as pending edits.
   The eager Settings module also installs one saved-preferences observer: UI size changes
   apply via CSS zoom across screens, never from the unapplied draft. U0's process generation
   invalidates old drafts/ETags and Health baselines before a new process snapshot arrives.
4. Apply outcomes follow status/kind and the optional structured outcome field, never message
   matching. Field pointers map inline; failed steps have a red bar; stale has amber;
   committed warnings use amber toasts and Health. U0 owns startup/degraded banners.
   Restart confirmation names affected channels; Cancel is default. D-054 reverses G9:
   removing an on-air channel does not open a dialog. TAKE/OUT/CLEAR rules remain U0/U1's.
5. Hotkey capture and the Test field consume keys while active, including Esc (OUT's default
   must be capturable); Cancel is explicit. Conflict rules share the validator. Layout is
   Standard by default; number pad is opt-in. Edit-mode controls are hidden until M5.
   Take-ID keys edit the show through rundownEdit, not the computer-settings Apply bar, and
   refresh through the shared session; failed edits leave the shared show unchanged.
6. Remote control shows the configured API address and typed request examples, read-only
   Take-ID lookup, expanded port-in-use recovery, scope/access token and RossTalk settings.
   The D-054 access-key action sits at the end of Remote control (placement for Usopp to
   confirm; rev-4 has no rotation mockup). It confirms before POST tokenRotate, updates the
   current in-memory session credential and shows the result only in this component until
   Done/unmount. No toast, diagnostics, logs or browser storage receive that result. Browser
   dev polls retain the rotated credential through an additive app helper. Desktop polls
   require ADR 0136's shell to reread the persistent token; not exercised on this branch.
7. Health renders NDI-only channel status, actual Off rows, counters and optional metrics,
   copy fidelity/timer notes, CEF page lag, remote/RossTalk state and newest-first last-50
   events. Optional gap fields render no placeholder. Reset counters moves this window's
   baseline; it never changes engine counters. The event observer starts on eager Health
   module import, stays active off-screen, and prefers even an empty engine event ring.
   Wizard thumbnails use the existing MonitorClient, close while the document is hidden,
   follow token changes, and close on unmount. No timing path changes.
8. The shared client gains only additive callable pending-route support and the in-memory
   browser-rotation helper; U0's routes/types/store remain the contracts. Unmerged endpoints
   are tested with fakes and retain their pending route guard.

## Verification and deliberate limits

- Pure table tests cover formats, wizard validation/defaults, settings diff/reload and every
  apply outcome, hotkey capture/conflicts, Remote derivations, recovery wording and event ring.
- happy-dom mounts cover OutputsCard/RuntimeBox, wizard multi-channel pattern cleanup,
  ApplyBar/OutcomeBar, dirty Settings drafts, no-confirm on-air removal, 409 reload/keep,
  port recovery, hotkey capture, rotation confirm/cancel/one-time result, Health and resets,
  and hidden/rotated thumbnail lifecycle. Snapshot changes list all proposed wording.
- U0-engine/app integration, physical NDI reception, human visual approval, native platform
  keystrokes and calibrated cold-replay timing remain acceptance work, not passing claims.
- Health displays journal counts without inventing a calibrated restore-time estimate. The
  predecessor's pure estimate helper is retained/tested but is not used for the restore cell;
  TODO(M6): replace with measured engine estimates (STATUS.md). Paths and shell controls
  needing absent GAP-A/E fields do not render fake values.

## Alternatives considered

Per-screen stores or transport-derived on-air state would fork U0 and can disagree with air.
Saving on each field edit would violate Apply and lose atomic rollback. Blocking wizard Next
without an NDI runtime would dead-end a clean install. Browser storage for the engine key
would retain a persistent credential; the current result is held in memory only.

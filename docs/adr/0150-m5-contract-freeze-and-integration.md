# 0150. M5 contract freeze, exclusive ownership and truthful artifact gates

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-08
- **Deciders:** franky (card t_832ef315, package A0)
- **Related:** PLAN §7 M5, §8; ADRs0140,0143–0149

## Context

Runtime, engine, two UI slices and acceptance run in parallel on isolated branches. Shared
files do not become visible between them until integration. A prose intention without a
compiling contract leaves them free to disagree about unsaved drafts, frame identity, asset
bytes, build artifacts or component callbacks. Successful mock tests cannot certify real
CEF/NDI playback or an actual third-party browser.

## Decision

1. A0 freezes `schemas/designed-graphic-v1.schema.json`,
   `noplayout-core/src/designed/{document,api}.rs`, `web/shared/{designed,editor-api,editor-ui}.ts`,
   `web/designed/runtime-contract.ts` and the contract/parity fixture inventory at its reviewed
   head. All following builders read these; requested changes come back to franky for one
   reviewed contract amendment and propagation to every branch. Frozen does not mean bugs
   cannot be fixed; it means builders do not independently patch copies.
2. JSON Schema governs document shape; Rust validates semantic references and resource bounds
   at the server edge. TS supplies compile-time types and a deterministic GDD projection.
   Rust and TS both assert the same committed route/GDD snapshots. Rust additionally executes
   the actual document schema, offline vendored GDD schema and example data. TypeScript has
   no schema-validator dependency: do not claim it ran JSON Schema when it only type-checked
   the fixture. No dependency is added to paper over this distinction.
3. All contract code is additive, apart from core module registration and the existing npm
   build command's additive runtime-bundle step. No routes, application capability, editor
   process, runtime evaluator or on-air behaviour is implemented by A0. The generated runtime
   throws TODO(M5-R); that is a truthful integration marker, not a playable placeholder.
4. The build artifact protocol is ADR0144. Vite emits one ES module plus a source/output
   digest manifest; E embeds only fresh verified bytes and otherwise exposes unavailability;
   K gates release packaging against missing/stale/stub bytes. A core-only test build may
   compile without a rendering artifact, but preview/export cannot report success then.
   No network fetch or npm installation occurs implicitly inside a core build.
5. U1 owns composition, draft/undo history and the live API adapter. U2 owns panels, receiving
   frozen props/callbacks from editor-ui.ts. A replacement document and its transaction id
   create ONE undo operation (drag coalescing explicit). Preview data is separate from field
   defaults. Unsaved changes preview through the E draft contract; only explicit Save
   publishes. No panel reaches into U1 store internals or creates a second network client.
6. File ownership and dependency order are in the delivered `a0-package-plan.md`, outside
   the repository. Each actual source/config file has one owner. R owns runtime+hostbus,
   E engine/library/editor-role/API, U1 shell/canvas/properties, U2 panels/timeline/transfer,
   K acceptance/oracle/kit. E owns core manifest/build wiring; K owns app main/manifest and
   xtask wiring; either registers the other's supplied functions rather than concurrent
   edits. Forbidden pump/guard/lead/recovery-threshold files stay forbidden to all packages.
7. ADR allocations: R0151–0154; E0155–0159; U10160–0162; U20163–0165; K0166–0169.
   Parallel import/preview/diagnostics follow-ups use0170+ and coordinate before touching a
   shared file. Existing accepted ADRs are not rewritten. Proposed M5 decisions take effect
   only on Caleb's approval of the combined PR.
8. Integrate R, E, U1, U2, K, then coordinated independent follow-ups, retaining additive
   commits and re-running all gates on the combined head. Before UI fanout the frozen props
   already compile; before real host integration E registers only R's explicit editor session,
   never a program channel. A conflict is reviewed by the owner/franky, never settled by
   silently dropping a sibling's test or changing its tolerance.
9. Unit/mock, host CEF, real Tauri authoring, NDI pixel/recovery, third-party browser and
   M2 co-load results are separate evidence classes. K cannot claim F7 from Robin's successful
   unrelated scoreboard smoke, or F1–F7 authoring from API-created documents. Aqua/noComms
   evidence remains Caleb's hands-on gate; Usopp owns visual review. A0 makes no claim that
   those acceptance runs already passed.

## Verification and rollback

A0 must pass fmt, workspace clippy, Windows-target core clippy, core tests and web check/tests,
plus standalone bundle and cross-language parity tests. No dependency, lockfile, auth policy,
fixture already present, timing threshold or renderer behaviour changes. Revert the additive
feature-branch commits to return to the original base; there is no production migration or
live state to roll back. Never merge, release or deploy as part of this package.

## Alternatives considered

A shared moving worktree risks lost work. Independent type copies defer disagreement until
integration. Public 501 routes falsely advertise capability. Successful mocks presented as
real hardware evidence conceal incomplete acceptance. These alternatives are rejected.

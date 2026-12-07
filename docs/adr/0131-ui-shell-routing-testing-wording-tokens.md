# 0131. UI shell: hash routes and full-page views, dialog and toast queues, happy-dom mount tests, wording modules with a snapshot, design tokens and bundled fonts

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-06
- **Deciders:** franky (card t_d0d66944, M4 UI round, package U0-web; decisions written in the UI plan §2 ADR-E, ADR-H and ADR-I)
- **Related:** UI.md rev 4 §0.2 (shell), §0.4 (wording rules), §0.7 (hidden, never greyed), §2.6 (startup prompts and banners), §4.1 (settings outcomes); `visual/design-tokens.md` rev 2 (locked, D-023); D-035; ADR 0004 (Svelte 5), ADR 0003 (Tauri); Usopp's wording pass `design/m4-wording.md` (t_ab62981e); PLAN §3 pins (`web/package.json`)

## Context

The shell is what every screen sits in: a top bar, a banner slot, modal dialogs and toasts,
and the switch between Playout, the wizard, Settings and Health. The round has three
front-end packages building screens in parallel against it, Usopp reviewing every on-screen
string, and no browser-automation tool in the pins. The repo had the design tokens inlined in
`App.svelte` and the system font.

## Decision

### Routing and shell (ADR-E)

1. Hash routes in `web/ui/App.svelte` through `shell/router.ts`: `#/playout` (default),
   `#/setup`, `#/settings/<general|outputs|hotkeys|remote|storage|diagnostics|about>`,
   `#/health` (`?window=1` for the second Tauri window, GAP-A6). Settings and Health are
   full-page views in `shell/Page.svelte` (title, ✕, Esc closes unless a dialog is open; the
   owner may ask before closing); the store and the events socket stay mounted; Playout's
   monitors unmount when Playout is not visible and reconnect on return (ADR 0133).
2. The top bar (`shell/TopBar.svelte`): the mode switch rendered from `shell/modes.ts`
   (`['playout']`; G2 (a): the Edit half is hidden until M5), the show menu
   (`shell/ShowMenu.svelte`: "New show…", "Open show ▸" A→Z with ✓ on the open one and "No
   other shows in the shows folder", "Save as…", "Renumber…" only once U1 registers it;
   Open/New while on air shows the engine's text, the count line and [Clear all and open] /
   [Clear all and start new show]), one light per channel (`shell/lights.ts`: worst output
   wins through `channelSummary()`, red with "NDI Runtime not installed" or "Settings not
   fully applied", hover lists each output, click → Health), the engine line ("noPlayout is
   starting…", "● ! Playout engine not answering · retrying" with its hover, "noPlayout has
   stopped…", "noPlayout is already open in another window…"), the ⚙ menu (Settings, Health,
   Output setup…, Copy diagnostics → `GET /diagnostics` to the clipboard with GAP-A5's
   fallback, About) and the clock (24 h / 12 h from `ui.clock24h`, tabular figures).
3. Banners sit under the top bar (`shell/banners/`): degraded (red, stays until a Reapply or
   Apply succeeds; [Reapply saved settings] [Open Settings] [Details]), written by a newer
   noPlayout ([Replace settings…] → confirm "Replace settings written by a newer noPlayout? A
   copy is kept in Backups." → `POST /settings/replace-newer` with `If-Match`), settings
   rejected ([Open Settings] [Details] [Dismiss]); the migrated toast once with [Show backup]
   (GAP-A4). Successful Reapply/Replace-newer responses display every `ApplyResult.warnings`
   message verbatim in amber (UI.md §4.1 rows 4/5), rather than a plain-success toast.
   Rejected banners distinguish defaults from last-good recovery via `loadedFrom`.
   Derivation is data (`bannersFor`), rendering is thin.
4. Dialogs and toasts are queues in `lib/ui.svelte.ts` rendered by `shell/Dialogs.svelte`
   (one modal at a time; focus input/default on open, trap Tab/focus while modal, restore the
   trigger after the queue closes; Enter = the default button with the `--take` fill,
   Esc leaves a field then cancels, modified Enter does not submit) and
   `shell/Toasts.svelte`. Shell actions other packages provide (`lib/actions.svelte.ts`:
   `renumber`, `key`, `focusRundown`) make their controls appear only once registered (UI.md
   §0.7: no dead controls). The `busy` → restore-prompt hook is `registerRestoreHook` in the
   session; U1 registers the prompt. A resolved key goes through `shell/keys.ts`: dialog Esc
   closes the dialog, a field's Enter/Esc leave the field, everything else reaches U1's
   handler directly. **D-054 (2026-12-07):** TAKE, OUT, CLEAR LAYER and CLEAR ALL never open a
   confirmation, and removing a channel with graphics on air acts at once (G9 reversed, U3);
   `shell/keys.test.ts` asserts no key path reaches the dialog queue. The one dialog on the
   show menu is m4-wording's "Graphics are on air" question about *opening another show*
   while on air (the engine refuses with CLEAR_BEFORE_OPEN); its [Clear all and open] is the
   operator's answer, not a confirm on CLEAR ALL.

### Testing (ADR-H)

5. Logic lives in `.ts` modules tested by vitest in node (store, events, api, routes guard,
   hotkeys, router, lights, banners, shows order, time, wording). Svelte components are thin;
   the risky ones get mount tests with **happy-dom 21.0.4**, pinned exactly in
   `web/package.json` (MIT, pure JS, no native code), used per file with
   `// @vitest-environment happy-dom` so node tests are untouched; `vite.config.ts` adds the
   browser resolve conditions in test mode so those files get Svelte's client runtime. This is
   the one new npm dependency of the round. No Playwright/WebDriver: neither is pinned,
   `tauri-driver` does not support macOS WebKit; end-to-end proof is package F.
6. The OpenAPI route guard checks path/method presence; the Rust snapshot check checks the
   committed OpenAPI document's freshness. Neither connects TypeScript fields to OpenAPI schemas
   (several schemas are opaque objects). `openapi_wire_fixtures_match_real_handlers` separately
   captures real HTTP-handler responses as TypeScript literals in
   `web/ui/lib/__fixtures__/engine-wire.ts`; `npm run check` checks their `satisfies Wire.*`
   declarations without casts. Coverage: all three listener variants, base health/child fields,
   Basketball library detail (including null action schemas), library versions, rename Change,
   empty rundown/playout, default settings and show summaries. Per-channel output/renderer
   ChildHealth and opaque supervisor fields are sampled through the health handler; an actual
   `hostbus::state::Dispatched` serde sample also checks the `{k, epoch}` output-clock slot.
   UUIDs, journal filename,
   process/time values and the time-seeded settings revision are normalized, not field names
   or types. This is sample coverage, not exhaustive schema generation: optional recovery
   additions, nonempty transport/restore responses and future v2 events still need their own
   fixtures/integration proof. Handwritten contract literals cover per-channel ChildHealth and
   a negative compile check requires OGraf action names. The engine's ListenerStatus OpenAPI
   `suggested_port` annotation remains U0-engine's correction; actual serde uses `suggestedPort`.
   The wire audit also cross-checked playout/events and restore structs, show document/edit/
   numbering enums, API response/body builders, settings document/status/problems, library
   import/delete/detail builders, health/output/recovery enums, diagnostics and app status.
   These are UI projections (opaque JSON remains unknown); TypeScript does not validate UUIDs,
   integer ranges or runtime payloads. GAP-E/H/A additions remain optional pending the engine.
7. Mount-test file names must differ from their pure-logic sibling by more than case
   (`banners.test.ts` + `Banners.mount.test.ts`): the repo is checked out on case-insensitive
   filesystems.

### Wording and tokens (ADR-I)

7. Every on-screen string is a constant or function in `web/ui/wording/<screen>.ts`
   (`shell.ts`, `errors.ts` here; U1–U3 add theirs), verbatim UI.md where it exists, Usopp's
   m4-wording pass where it does not, `// WORDING: Usopp to confirm` on the few neither has;
   `wording/wording.test.ts` snapshots the list (`__snapshots__/wording.test.ts.snap`) for
   his card and refuses JSON, paths and status codes in any string (§0.4).
8. `visual/design-tokens.md` rev 2 becomes `web/ui/tokens.css` custom properties (colour,
   tally, state, type, spacing, radii, fixed sizes, the one dialog shadow) plus the base
   element styles (buttons incl. the dashed disabled style without opacity, inputs, lights,
   chips, the caps label, the checkerboard) and `tabular-nums` on numbers that change. Inter
   (variable, 100–900) and JetBrains Mono (400) are bundled under `web/ui/fonts/` with their
   OFL files and a NOTICE entry; `.gitattributes` exempts the licence texts from whitespace
   checks so they stay byte-identical.

## Consequences and verification

- U1–U3 build inside one shell with one dialog/toast API, one wording convention and one
  stylesheet; Usopp reviews one snapshot file.
- `web/ui/shell/router.test.ts`, `lights.test.ts`, `banners/banners.test.ts`,
  `shows.test.ts`, `lib/time.test.ts`, `wording/wording.test.ts`; mount tests
  `shell/TopBar.test.ts` (mode, show name, clock 24 h / 12 h, lights with the red reason and
  the click to Health, the ⚙ entries, the four engine states) and
  `shell/banners/Banners.mount.test.ts` (rejected + dismiss, newer → confirm → replace-newer
  with `If-Match`, degraded → reapply → "Settings applied", migrated toast once).
- Manual: `cargo xtask web && cargo xtask run` shows the shell against the real engine.

## U1 implementation addendum (2026-12-07; still proposed)

U1 fills the Playout grid and exposes typed `monitors`, `strip`, and `dataPanel` snippets
for U2; no placeholder is rendered for an absent region. Rundown state, structural edits,
transport derivations and restore offers consume the shared store/routes. A process
`generation` change resets U1's transient view, library cache and in-flight cue identity;
old library work cannot overwrite a newer cache. Failed restore requests remain retryable.
Renumber preview is hidden until GAP-E4 is in the shared routes table, not simulated with
client arithmetic; fake-route tests cover collision and stale-preview handling.

The locked 1920px anatomy remains unchanged. At narrower desktop widths the readout/cuts
wrap together, retaining the locked key and zone sizes rather than letting CLEAR controls
fall outside the window. Browser fixture geometry at 1280px changed from a 1650px document
width to 1280px. This responsive interpretation and all appearance still need Usopp's
built-screen review; it is not a claim of native visual parity. No new ADR number is used:
U1 implements this round's ADR-B/D/E/H/I rather than introducing a different architecture.

## Alternatives considered

- A router dependency: rejected (not pinned, four routes).
- jsdom: rejected (heavier, slower, and happy-dom covers `mount`).
- Keeping the system font: rejected by the tokens (the look must be identical on macOS,
  Windows and Linux).

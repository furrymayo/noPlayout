# 0136. Attached mode: persistent launch token with rotation, port discovery, CORS and the development origin

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-07 (first draft 2026-12-06; the token became persistent with D-054 (a))
- **Deciders:** franky (card t_d0d66944, M4 UI round, package U0-engine; common-ui.md items 2–4); Caleb (D-054 (a), 2026-12-07)
- **Related:** PLAN §2.12, §7 M4 "Done when" (kill the app only → relaunch reattaches); ADR 0093 (superseded for HTTP by this and ADR 0129), ADR 0115, ADR 0121 §8, ADR 0125 §8; UI.md rev 4 §0.2, §4 Remote control; D-054; ui-plan §1.9 GAP-E10, GAP-E11, GAP-A1…A6

## Context

The M2 app spawned the engine with `--port 8686` (harness mode, ADR 0121 §8: settings
ignored) and a fresh per-launch token in the environment; an app that found an engine already
running had no token, so the monitor socket and "Check again" were unavailable (ADR 0093 §2
`TODO(M4)`). The UI round fetches the engine directly from the Tauri origin (ADR 0129), which
needs CORS answers; the vite dev loop needs one more origin. PLAN's M4 "Done when" requires
"kill the app only → relaunch reattaches with nothing replayed" with the full UI working.
Caleb decided (D-054 (a)) that the token must survive engine and app restarts so controllers
keep working, and that rotation is an explicit user action.

## Decision

1. **Ordinary launch and port discovery (GAP-A1).** The app spawns `noplayout-engine` with no
   `--port` and no token in the environment, so the engine takes its port from settings. It reads
   `<data>/engine.holder` (`pid N port P`, written once the public listener is bound, or the
   private origin's port when the public bind failed, ADR 0125 §8), accepts the line only when
   `N` is its child's pid, and polls `GET /api/v1/health` there. Exit code 3 (the lock is held)
   means an engine is already running: the app attaches to the holder's port instead and never
   stops that engine. `engine_status` carries `mode`, `port`, `dataDir`, `tokenPath`, `token`
   and the health document. This is in-process IPC to the app's own webview, never HTTP.
   The main window is built before start/attach runs on a background thread; IPC status stays
   responsive while startup waits. `mode: starting` is set before the worker spawns and remains
   until it publishes spawned/attached/failure; a matching Health PID cannot recover an in-flight
   startup as attached. Starting status has no not-ready or missing-token error, and the UI
   displays `Engine: starting…` (WORDING: Usopp to confirm) while continuing to poll.
   Exit cancels and joins startup before stopping any owned
   child. In `mode: none`, every status / Check again re-reads the holder so an engine started
   later is discovered; only matching Health PID establishes an attachment and clears the
   previous startup error. A late-discovered engine is never stopped by the shell.
2. **Persistent launch token (GAP-E11, D-054 (a)).** `noplayout_core::token::LaunchToken` owns
   the engine's launch token in `<data>/engine.token`: created once (temp file + fsync + rename,
   mode 0600 on unix, the per-user data directory's default ACL on Windows), read and reused on
   every later start, never deleted on exit, never regenerated per launch. A missing, empty or
   malformed or non-regular file gets a fresh token (logged at warn, never the value); symlinks
   are replaced, never read or chmodded through. Other read errors fail startup with a plain
   message naming the file, without overwriting it. New credentials are 128 OS-random bits,
   hex encoded through the already-locked `getrandom` 0.4.3; old UUID-shaped files remain valid.
   A unix mode wider than 0600 is tightened on the opened regular file with a warning. The file
   holds the token only. `NOPLAYOUT_UI_TOKEN` stays a
   harness / dev override: used as given, not persisted, not rotatable (409). `noplayout-engine
   ctl` falls back to the data directory's file when the variable is unset.
3. **Rotation.** `POST /api/v1/token/rotate` (loopback peers presenting the current token in
   `x-noplayout-token`, behind the same Origin/Host gate as every state-changing POST) writes the
   new token to the file first, then switches every check (the gate, the internal routes, the
   monitor sockets, the diagnostics redaction) to it at once; the old token is refused from that
   response on; the new token is returned once in the body `{token}`. Rotations serialize on one
   mutex, comparing the presented credential again under that lock; a concurrent caller with
   the now-obsolete credential gets 401 `TOKEN_REQUIRED`, never a second rotation. The handler
   spawns the rotation on its owned `Arc<LaunchToken>` and awaits the task; a disconnected
   request cannot cancel the atomic write followed by in-memory publication and revocation.
   The Settings
   button that calls it is U3's, after a confirm (rotation breaks every
   controller). Rotation publishes a generation watch: every `/ws/events` and `/ws/monitor`
   connection admitted with the launch token closes with policy code 1008 within one second,
   including an upgrade already in flight. Connections admitted with the user access token
   stay open on `/ws/events`. Clients reconnect
   with the new token (the app re-reads it through `engine_status`), never retry the old one.
   The engine logs the fact of a rotation, never a value.
4. **The app reads the token** from `engine.token` after the engine answers (spawned or attached),
   and `engine_status` re-reads it on every call so a rotation is picked up without a restart.
   The token stays in the app's own webview IPC; never in logs, HTTP Health or diagnostics.
5. **CORS and the development origin (GAP-E10, common-ui §2–3).** The gate's cross-origin rule
   (ADR 0125 §8) and the CORS answers share one allow-list, `http/rebind.rs::app_origin`: the
   packaged Tauri webview's exact origin (`PACKAGED_APP_ORIGIN`: `tauri://localhost` on macOS
   and Linux, `http://tauri.localhost` on Windows; no other port or scheme alias, review
   t_5862947a R2) plus `NOPLAYOUT_DEV_ORIGIN`
   when set (one exact origin, read once at start, logged at warn, never set by the kit or the
   app). Only the packaged origin is admitted ahead of the cross-site rule; the development
   origin is opt-in and admitted only for requests that are not `Sec-Fetch-Site: cross-site`
   (the vite dev page at `http://localhost:5173` is same-site with the engine). For those origins: `OPTIONS` answers 204 with `Allow-Methods: GET, POST, PUT, PATCH,
   DELETE`, `Allow-Headers: content-type, x-noplayout-token, if-match, authorization` and a
   10-minute max-age, before the scope/token check (a preflight carries no credentials); every
   other answer echoes the origin with `Expose-Headers: etag, retry-after` and `Vary: Origin`.
   Any other origin gets no CORS header at all. No crate, feature or pin changed.
6. **App shell commands (GAP-A2…A6)** in `crates/noplayout-app`: `lan_addresses` (non-loopback,
   non-link-local IPv4 of the interfaces, through the pinned `sysinfo`); `open_external(url)`
   with the explicit HTTPS allow-list `ndi.link`, `ndi.video`, `www.ndi.video`, `ograf.ebu.io`
   (default HTTPS port only; no embedded username/password),
   and the engine's own `http://127.0.0.1:<port>` origin (`/api/docs`); `open_ndi_link` kept as
   its M2 alias; `reveal_path(path)` for paths that canonicalise under the data directory only
   (`open -R` / `explorer /select,` / `xdg-open`); `copy_text(text)` through `pbcopy` / `clip` /
   `wl-copy` or `xclip`; `open_window(route)` creating or focusing the `health` window on
   `index.html#/health?window=1` (the only route; its label is in the capability). The CSP adds
   `http://127.0.0.1:*` to `connect-src` and `img-src`.

## Contract changes (against ui-plan §1.9 / ADR 0129)

- `engine_status.token` is retained (common-ui item 4 correction, 2026-12-07 10:05); the shell
  adds `dataDir` and `tokenPath`. No separate `engine_token` command is needed.
- Shell commands and their pure-part tests are implemented; native visual confirmation remains
  a separate acceptance check.
- `token` and `tokenPath` stay in `engine_status` IPC. The app rereads the key after rotation
  and polls Health with it, including when the saved API requires a separate access token.
  The current holder port is reread after a Settings port change.
- `POST /api/v1/token/rotate` is new (not in the plan).

## Consequences

- Controllers (Companion, the kit's `show-api.sh`) configured with the launch token keep working
  through engine and app restarts; a rotation is the one event that breaks them, by design.
- An attaching app has the token and the full UI (monitor sockets, "Check again") as a spawning
  one does; "kill the app only → relaunch" replays nothing.
- The token file is owner-only; another local user cannot read it. The directory sync after the
  rename is best effort (a crash between the file write and the in-memory switch leaves the
  file ahead, which the next start reads; never a token nobody holds).
- Tests: `token::tests` (create once, reuse, 0600, tighten, malformed → new, rotation
  serializes), `tests/token_persistence.rs` (a real `noplayout-engine` on fake children:
  relaunch keeps the token; rotation → old 403 on the internal route and the monitor socket,
  new 101/200; rotation old key 401; never in Health, the bundle or the logs), `http/rebind.rs` and
  `http/api_tests/gate.rs` (dev origin exact; preflight 204 before the token check; echo and
  exposed headers for app origins only), `noplayout-app` unit tests (holder-line parsing,
  link allow-list, reveal path check, window routes, LAN filter).

## Alternatives considered

- Per-launch token written on start and removed on exit (the 2026-12-06 draft): every engine
  restart broke every controller and the app had to re-read the file per launch; rejected by
  D-054 (a).
- Serving the UI from the engine's private origin into the Tauri window (no CORS): the window
  URL is known only after start and needs remote-domain IPC; rejected (ADR 0129).
- `tower-http`'s `cors` feature: a pin/feature change for forty lines; rejected.
- A Tauri opener / clipboard / fs plugin for the shell commands: not pinned; the OS has the
  commands; rejected.

# 0093. UI routes from the webview: `?token=` on the monitor WebSocket, "Check again" relayed by the app, allow-listed link opening

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-11-30
- **Deciders:** M2 part B worker (t_2d28b380); Franky to confirm at integration
- **Related:** PLAN.md §2.12 (exposure), §4.1; E-034 (internal routes need the launch token);
  M2 design M2-D4, M2-D6, M2-D8; UI.md rev 4 §0.5, §1.5; ADR 0003 (Tauri), ADR 0034, ADR 0091

## Context

The engine's UI routes are loopback + per-launch token, presented in the `x-noplayout-token`
header. The Tauri webview has three needs the header cannot serve: a browser `WebSocket` cannot
set headers; a cross-origin `fetch` from the webview origin to `http://127.0.0.1:<port>` with a
custom header triggers a CORS preflight the engine does not answer; and "Get NDI Runtime from
ndi.video ↗" must open the system browser, while the workspace pins carry no opener plugin
(dependency bumps are deliberate PRs).

## Decision

1. **Monitor WebSocket token in the query string.** `/ws/monitor/<channel>/<source>` accepts the
   UI token from the header **or** `?token=`. The route stays loopback-only; the token is the
   same per-launch token (74 random bits, `new_token`), handed to the webview by the app's
   `engine_status` (`token` field). Only the monitor route takes the query form; the POST routes
   keep the header.
2. **"Check again" goes through the app.** The Tauri command `ndi_check_again` posts
   `/api/v1/outputs/ndi/check` with the token the app already holds (`client::post_json`), so no
   cross-origin request leaves the webview and no CORS middleware is added to the engine. In
   attached mode (the app found an engine it did not start) the app has no token and the button
   reports that in plain words (`TODO(M4)`: the settings store / app launch model decides how an
   attached app gets a token).
3. **External links** (`ndi.video ↗`, the install URL) open through the Tauri command
   `open_ndi_link`, which runs the OS's open command (`open`, `cmd /C start`, `xdg-open`) and
   refuses anything but `https://ndi.link/…`, `https://ndi.video/…`, `https://www.ndi.video/…`.
   Outside Tauri (vite dev) the UI falls back to `window.open`.
4. **CSP:** `connect-src` gains `ws://127.0.0.1:*` and `ws://localhost:*`; `img-src` gains
   `blob:`. Nothing else is widened.

## Consequences

- The token appears in the WebSocket URL, which a local process could read from the engine's
  access log if one existed (there is none) or from the webview's devtools; it already lives in
  the app's environment and the engine's environment, so this adds no new exposure class
  (§2.12: the token guards against accidental cross-talk, not a local attacker).
- The engine needs no CORS layer and no new dependency; the app stays the only HTTP client of
  the UI routes apart from the WebSocket.
- Rejected: `Sec-WebSocket-Protocol` as a token carrier (works but abuses the subprotocol
  field and still leaves `fetch` needing CORS); `tauri-plugin-opener` (a new pin, PLAN §3).

# noPlayout

A free, cross-platform (Windows, macOS, Linux) broadcast graphics playout engine in Rust, built on
the EBU [OGraf](https://ograf.ebu.io/) v1 standard. Graphics render in an offscreen Chromium
(CEF) and go out over NDI® and as web outputs. See [`IDEA.md`](IDEA.md) for what it is for and
[`PLAN.md`](PLAN.md) for how it is built.

**Status:** M2 in progress (NDI output, test pattern, health, receiver-side oracle). Graphics load,
play and go out as an NDI® source; the timing reference runs are pending. See [`STATUS.md`](STATUS.md).

## How to try it

There is no full operator UI yet (M4); you drive a channel from the command line. You need the
NDI 6 Runtime (macOS: <https://ndi.link/NDIRedistV6Apple>, Windows: <https://ndi.link/NDIRedistV6>;
Linux: the NDI SDK from ndi.video) and an NDI receiver such as NDI Studio Monitor. After
`cargo xtask cef` (below), from the repository root:

```sh
cargo xtask web                        # build the host page into web/dist
cargo xtask self-test --release        # build engine, output process and renderer; prints PASS
export NOPLAYOUT_UI_TOKEN=try-it       # any string; ctl must send the engine's token
NOPLAYOUT_HOST_DIR=web/dist/host ./target/release/noplayout-engine --port 18790 &
E=./target/release/noplayout-engine
$E ctl --port 18790 test-pattern on    # "NOPLAYOUT Main": bars, an alpha ramp, a moving box
$E ctl --port 18790 test-pattern off
$E ctl --port 18790 import fixtures/basketball-ograf-package/bball-scorebug   # prints manifestUrl
$E ctl --port 18790 load 10 <manifestUrl>
$E ctl --port 18790 play 10
$E ctl --port 18790 update 10 '{"homeScore": 3}'
$E ctl --port 18790 inspect            # mirror state and host-bus counters
$E ctl --port 18790 kill-renderer      # the standby takes over; the graphic stays loaded
curl -s -H "x-noplayout-token: try-it" http://127.0.0.1:18790/api/v1/health   # NDI senders, receivers, drops
```

Open **NOPLAYOUT Main** in your NDI receiver: one Fill+Alpha source by default. Until the
settings screen arrives in M4, the output is configured with environment variables on the engine:
`NOPLAYOUT_NDI_LAYOUT=fill-key` sends two sources, `NOPLAYOUT Main FILL` and `NOPLAYOUT Main KEY`,
for a switcher's fill and key inputs; `NOPLAYOUT_NDI_FILL=shaped|unshaped` picks the fill type;
`NOPLAYOUT_NDI_NAME` renames the source; `NOPLAYOUT_NDI=0` turns NDI off. If the runtime is
missing, health says so and the engine keeps running; install it and run
`$E ctl --port 18790 ndi-check` (the app's "Check again"). `cargo xtask run` opens the app with
the Program monitor and the Health panel.

Each command prints the graphic's result (`statusCode` 200). `cargo xtask conformance --release`
runs every EBU example and Basketball graphic through the real renderer and compares pixels with
the goldens. Stop the engine with `kill %1`.

## Build and run (developers)

Prerequisites: Rust via rustup (the pinned toolchain in `rust-toolchain.toml` installs itself),
Node.js 24+, Git. Linux also needs the Tauri v2 system packages
(`libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libayatana-appindicator3-dev libxdo-dev libssl-dev libudev-dev`)
and Chromium's usual runtime libraries (nss, atk, cups, gbm, xkbcommon, alsa; any desktop install has them).
Windows needs the MSVC build tools and WebView2 (preinstalled on Windows 11).

```sh
cargo xtask cef        # download and export the pinned CEF (156.0.31) into target/cef, once
cargo xtask run        # build the web UI, the engine, the renderer and the app, then open the app
```

The window should read **Engine: running · Renderer: CEF 156.0.31 OK**.

Other tasks:

| Command | What it does |
|---|---|
| `cargo xtask self-test` | headless smoke: the engine starts the output and renderer processes and checks each `Hello` |
| `cargo xtask bundle` | build the renderer; on macOS, lay out its dev app bundle (CEF needs one) |
| `cargo xtask web` | `npm ci` + `npm run build` in `web/` |
| `cargo xtask preflight` | run the local checks CI can't and write `target/preflight/<os>-<arch>-<commit>.json` |
| `cargo xtask licences` | check that the renderer's dependency tree holds nothing copyleft (E-032) |
| `cargo deny check` | licence allowlist, sources and advisories (`deny.toml`) |

Local gates before a push: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
`cargo test --workspace`, `cargo deny check`, and in `web/`: `npm run check` and `npm test`.

## Layout

| Path | What |
|---|---|
| `crates/noplayout-core` | engine library and the `noplayout-engine` binary (API, supervision, logs) |
| `crates/noplayout-renderer` | CEF offscreen renderer process |
| `crates/noplayout-output` | output process: the slot clock, paint selection, NDI senders, monitor tap |
| `crates/noplayout-proto` | engine ↔ child control protocol |
| `crates/noplayout-app` | Tauri v2 desktop app |
| `crates/noplayout-pixels` | premultiplied ↔ straight alpha, KEY expansion, monitor JPEGs |
| `crates/noplayout-ndi` | NDI senders and receiver over grafton-ndi (runtime loaded at run time) |
| `crates/noplayout-oracle` | frame oracle: judges paint dumps and, as `noplayout-oracle receive`, an NDI receiver |
| `crates/noplayout-{frames,datasource,decoder-oes}` | paint ring and clock; skeletons for later milestones |
| `crates/xtask` | build tasks |
| `web/` | Svelte UI |
| `fixtures/` | test fixtures (byte-identical; never reformat) |
| `docs/adr/` | architecture decision records; `docs/01-decisions.md` holds product decisions |

## Licence

Apache-2.0 ([`LICENSE`](LICENSE)); third-party notices in [`NOTICE`](NOTICE).
NDI® is a registered trademark of Vizrt NDI AB. noPlayout does not include the NDI SDK.

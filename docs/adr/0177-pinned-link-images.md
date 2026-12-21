# 0177. Web-linked images are pinned to a content-hashed local copy behind a guarded fetcher

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-13
- **Deciders:** franky (card t_8fc1ca06); Caleb (D-064, "approved A")
- **Backfilled:** no
- **Related:** ADR 0044, 0060, 0102, 0118, 0122, 0125, 0140, 0143, 0174
- **Sources:** `docs/01-decisions.md` D-064; Robin's research report `2026-12-13-noplayout-url-image-cache` (card t_cdd5b193), §§2, 5, 6, 7 and the "ADR rules" list in §8; code read at `afa3c29`: `playout/effective.rs`, `playout/actor.rs` (`Origin`, `send_keys`), `playout/link_runtime.rs`, `show/document.rs`, `show/model.rs` (undo keeps `onAir`), `http.rs` `base_router`.

## Context

An OGraf Image field (`gddType: file-path/image-path`, a JSON string) may hold an absolute http(s) URL. Today that URL reaches CEF unchanged. Robin's report (§2 I4–I6, §7) shows why that is not safe for air:

- The renderers run CEF with no profile `cache_path`, so the HTTP cache is in memory only (≤ 50 MiB), per renderer, and lost on every restart. Main, standby and preview each fetch on their own, and a K3/K4 recovery fetches again at the worst moment.
- Chromium has no `stale-if-error`. Offline, the image fails and the basketball fixtures hide the `<img>`: the logo disappears on air without an error.
- The first fetch can land after TAKE (pop-in).
- A URL in any field makes the renderer GET any address, LAN gear and loopback included. ADR 0102's "the renderer loads one page from the engine's loopback port" is an assumption, not an enforced rule.

Every item-data send already goes through one builder, `effective_data` (ADR 0174). D-064 approves the "pinned link" design and LAN policy A.

## Options considered

1. **Persistent Chromium disk cache or a service worker.** Rejected by the report (§4): brings back the background state ADR 0102 removed, still per renderer and evictable, no stale-if-error; a service worker sees opaque responses and resets when the engine port changes.
2. **Engine as a caching proxy URL** (`/proxy?u=…`). Rejected: on a cache miss it fetches at TAKE, and a URL-fetching route is an open relay to guard.
3. **Rewrite the saved field to a local path.** Rejected: loses the link (no refresh), and saves a port-bound loopback URL into a portable show.
4. **Pinned link (chosen).** The typed value stays the URL. The engine fetches it off the air path into a content-addressed store and records a pin. `effective_data` substitutes the engine-served copy at delivery.

## Decision

Choose option 4. The rules below are numbered so code, tests and review can cite them.

### 1. What is a candidate

1.1 A field is an **image field** when its top-level schema property has `type` string (or a type array whose first non-null entry is string) and `gddType` whose first `/`-segment is `file-path` and which ends in `image-path` (today: exactly `file-path/image-path`). `ResolvedGraphic` caches this flag beside the ADR 0174 field facts (`FieldSpec.image`). No nested traversal, same as ADR 0174.

1.2 A value is a **link** when it parses (WHATWG, the `url` crate) as an absolute URL with scheme `http` or `https`. Relative package paths, `data:` URIs and every other scheme are untouched: today's behaviour. Pins are keyed by the URL's serialization from the parser, so `HTTPS://Example.com/a.png` and `https://example.com/a.png` share one pin.

1.3 Non-image fields are not inspected (see rule 9, scope).

### 2. Pins live in the show; bytes live in the engine's store

2.1 The show document gets `mediaPins: { <url>: Pin }`, schema version **3**. `Pin` = `{ sha256, mediaType, bytes, width, height, fetchedAt, etag?, lastModified?, previous? }`, where `previous` is `{ sha256, mediaType, bytes, width, height, fetchedAt }` of the pin it replaced (one level). Pins are shared by every item that uses the same URL.

2.2 v2 shows migrate on open by adding `mediaPins: {}` (the ADR 0171 migration pattern: add only the new field). A v3 show opened by an older noPlayout gets the existing "saved by a newer noPlayout" refusal.

2.3 Pins are owned by the media service, **not the edit journal**, exactly like `onAir` (ADR 0118 §4): undo and redo keep the current `mediaPins`. A background fetch must never land in, or be erased by, the operator's undo stack. This replaces the report's rule 7 ("a changed image is one undoable edit"): with snapshot undo, an undo of an unrelated typed edit would otherwise drop or revert pins. Getting a replaced image back is the explicit **"Use previous image"** action, which swaps `previous` and current (and is itself reversible the same way). The replaced bytes stay in the store (rule 2.6).

2.4 Pin changes mark the show dirty and ride the normal autosave/save (ADR 0122). On save, pins whose URL no item's image field references are dropped. At most **512** pins per show (show limits); past that, new links get the "not saved" state.

2.5 The store is `<data>/media/<sha256>.<ext>`, the extension from the sniffed type (rule 4.5), written through the existing `settings::fs::atomic_write` pattern into a temp name and renamed; never edited in place. A new image is a new hash.

2.6 No automatic garbage collection in this slice. Hashes referenced by a show, the on-air journal (ADR 0044) or a held instance must never be deleted; a later "clean unused images" action implements that rule. Growth is bounded by operator activity and the caps in rule 4.

### 3. Delivery: the one builder substitutes the copy, and on-air instances never swap

3.1 `effective_data` gains a media view argument. For each image field whose typed value is a link:
- **pinned and the file verified present** → the value becomes the root-relative path `/media/<sha256>.<ext>`. It resolves against the graphic's module URL or the host page to the engine origin that served the page, so no port or host is baked in and web outputs (M3) get the same value;
- **blanked** (rule 5.4: a refused address, or bytes the fetcher rejected with no saved copy) → the value becomes the empty string, with a red warning. Bytes the fetcher just rejected must not reach CEF either: a pixel bomb is an air risk on the 8 GB M2;
- **otherwise** (no attempt yet, a fetch running, or the latest attempt ended `unreachable`, `timeout`, `tls` or `httpStatus` with no copy) → the URL passes through unchanged (today's behaviour), with the amber "not saved for offline" warning.
With a saved copy, every failure keeps the copy. Media warnings are a separate list from link warnings; they don't make the field "refused" in the ADR 0174 sense.

3.2 Linked fields (ADR 0174) resolve first; a linked value that is itself a link is then substituted the same way.

3.3 **Never swap on air.** `Origin` records, per image key, the typed URL the instance went on with. Every send to an **existing** instance (live sends, typed live edits, Update now, unfreeze, the ADR 0174 recovery re-push) uses the instance's held value (`Origin.data[key]`) for an image key whose typed URL is unchanged. A changed pin, a pin that arrives after TAKE, or a pin dropped to "refused" therefore only reaches the next CUE/TAKE of that item. Changing the URL itself on an on-air item with live updates on is an operator edit and is sent like any typed live edit, using the new URL's current state. Candidate image keys are compared by URL identity as well as resolved value. After a successful dispatch, or an identical-value no-op, every candidate image key past the variable-refusal filter advances its held URL identity, even when two URLs resolve to the same `/media/…` path. A failed dispatch never advances that instance. Frozen recovery pending checks use this same advanced identity.

3.4 CUE, fresh TAKE and TAKE's stale-preload refresh build from current pins. They never wait on a fetch. No network I/O runs on any delivery path.

3.5 Recovery: K1–K4 replay the journal, which holds the data as dispatched (`/media/...` for pinned images), and the store never deletes those hashes (rule 2.6). Recovery therefore uses the copy with no network, by construction. The test list (rule 10) proves it.

### 4. The fetcher and its guard

4.1 HTTP client: `reqwest` 0.13.5 (already in `Cargo.lock`) as a direct `noplayout-core` dependency, TLS through rustls 0.23 with the `ring` provider already in the graph (no new crypto build dependency), platform trust store. `cargo deny check` and `cargo xtask licences` must pass. The renderer does not link it (E-040).

4.2 Client settings: `no_proxy()` (a system proxy would resolve names out of our sight), no cookie store, `referer(false)`, redirect `Policy::none()`, `https_only` off (plain http is allowed, see 4.4), connect timeout 5 s, total 20 s, User-Agent `noPlayout/<version>` with no operator identity. **No `danger_accept_invalid_certs` or any "trust anyway" switch, anywhere.** Never spoof a browser UA or a Referer.

4.3 **Destinations are checked in the resolver, and the client connects only to what the resolver returned.** A custom `reqwest::dns::Resolve` resolves A and AAAA and classifies IPv4-embedded IPv6 forms by their embedded IPv4 address: IPv4-mapped (`::ffff:0:0/96`), IPv4-compatible (`::/96`, with `::` and `::1` still refused), IPv4-translated / SIIT (`::ffff:0:0:0/96`), well-known NAT64 (`64:ff9b::/96`), and 6to4 (`2002::/16`, IPv4 in bits 16–48). It returns only addresses that pass. No `resolve()` overrides are ever added. A literal-IP host is checked the same way before the request. This closes DNS rebinding: there is no second lookup between check and connect.
- **Always refused:** loopback 127/8 and `::1`, unspecified 0/8 and `::`, link-local 169.254/16 and `fe80::/10`, multicast 224/4 and `ff00::/8`, broadcast 255.255.255.255, the IANA special-purpose reserved blocks (240/4, documentation ranges), and the host name `localhost` with its subdomains. IPv6 additionally refuses local-use NAT64 `64:ff9b:1::/48` (the embedded IPv4 position cannot be inferred), discard-only `100::/64`, IETF protocol assignments `2001::/23`, documentation `2001:db8::/32` and `3fff::/20`, SRv6 SIDs `5f00::/16` and deprecated site-local `fec0::/10`. After the IPv4-embedded forms and LAN class are handled, only `2000::/3` minus these blocks is public; everything else is refused.
- **LAN (needs approval, rule 5):** RFC 1918 10/8, 172.16/12, 192.168/16; CGNAT 100.64/10; ULA `fc00::/7`. Domain approval keys remove one trailing DNS dot and lower-case the host, so both DNS spellings share one approvable `host:port` key.
- If a name resolves to a mix, the refused and unapproved addresses are dropped; the fetch fails as "blocked address" when none remain.

4.4 Redirects: a manual loop of at most **5** hops. Every hop re-runs 4.3 and rule 5 with a fresh resolver context for that hop's host and port. An https → http downgrade is refused. Only http and https are followed.

4.5 Response checks, all enforced on the stream:
- status 200 (304 only on a conditional revalidation, rule 6.3);
- body cap **16 MiB** counted on the bytes read (not on Content-Length), **2 MiB** for SVG;
- type from **magic bytes**, Content-Type ignored: PNG, JPEG, GIF, WebP, AVIF; SVG when the document, after an optional UTF-8 BOM, XML declaration, comments and whitespace, starts with an `svg` element. Anything else is "not an image";
- dimensions read from the header without decoding (the `imagesize` crate or an equivalent pinned header reader); **width × height ≤ 16,777,216** (the ADR 0143 §10 raster limit), else "too large". AVIF uses the maximum width and maximum height across every `ispe` in `ipco`, conservatively including thumbnails and auxiliary properties. Above 2048 × 2048 the pin carries a soft "large image" warning for the 8 GB M2;
- **SVG is rejected, not sanitised.** Parse it with `quick-xml` (already in `Cargo.lock`) and reject on any DOCTYPE or ENTITY declaration, a `script` or `foreignObject` element, any attribute whose name starts with `on`, any `href`/`xlink:href` that isn't a `#fragment` or a checked base64 `data:image/` raster URI, any `javascript:` value, any unclosed element at EOF, or any parse error. Non-UTF-8 SVG is rejected. Each nested raster must base64-decode successfully, identify as PNG, JPEG, GIF, WebP or AVIF by magic bytes with matching declared type, and have readable header dimensions. Nested SVG and other types are refused. Each nested image and the running sum of nested image pixels across the document must stay at or below the same 16,777,216-pixel cap. Refuse `@import` and any `url(` target other than a same-document `#fragment` in `<style>` text (including CDATA), `style` attributes and presentation attributes (`fill`, `stroke`, `filter`, `clip-path`, `mask`, `cursor`, `marker-*`). CSS rules run on both comment-deleted and comment-as-space forms; animation `attributeName` is matched on its trimmed, case-insensitive local part after the last colon. CSS escapes are refused rather than interpreted. Refuse the CSS function tokens `image-set()`, `-webkit-image-set()`, `image()` and `cross-fade()`, refuse `href` and `xlink:href` animation targets on `set`, `animate`, `animateTransform` and `animateMotion`, and check their `to`, `from`, `by` and `values` as CSS. Rejecting keeps one rule we can test; logos don't need script.

  Round-6 additions, in case the SVG text is ever inlined as HTML: CSS rules also run on the raw form with comments intact, because CSS opens no comment inside a string or `url()` token (a genuine comment mentioning an external `url(` is over-refused, which is fine for logos); `src()` and `-webkit-cross-fade()` join the refused function tokens; an animation `attributeName` whose local part starts with `on` is refused. Refuse, by case-insensitive local name, the HTML elements that end foreign content in the HTML parsing spec (`b` … `var`, and `font` only with `color`, `face` or `size`) plus `iframe`, `object`, `link`, `base`, `form`, `input`, `video`, `audio`, `source`, `html`, `frame`, `frameset`, `noscript`, `template`, `textarea`, `select`, `button`, `applet`, `param`, `picture`, `track` and `math`; refuse `srcdoc`, and `src`, `data`, `poster`, `action`, `formaction`, `background`, `codebase`, `archive` and `ping` unless the value is a `#fragment` (`data-*` is unaffected). This is still a deny-list, not an SVG allow-list, so editor metadata such as `sodipodi:namedview` and `rdf:RDF` stays accepted.

  Round-7 additions, so the XML and HTML tokenizers agree on where every tag starts and ends: refuse any element or attribute name that is not an XML `Name` (so `<img/src=…>` cannot hide a name and attribute from the rules above); refuse a comment whose content contains `--` or starts with `>` or `->`, a processing instruction or XML declaration containing `>` (`<?xpacket?>` stays accepted, `<?xml-stylesheet?>` stays refused), and any `<` inside a comment or CDATA section; add `srcset` and `imagesrcset` to the `#fragment`-only URL attributes (`<image>` becomes an HTML `img` inside `desc` and `title`).

  Round-8 additions: after every `style` start tag, self-closed or not (HTML ignores `/>` on `style`), the CSS rules also run over the raw source text an HTML parser would read as CSS, up to the first `</style` followed by whitespace, `/` or `>`, so comments, processing instructions, child tags and their attribute values, and undecoded entities inside a `style` cannot carry CSS past them; the rule ignores context, so an inert SVG-level `<style><!-- url(https://…) --></style>` is refused too.

4.6 Concurrency: at most 4 fetches in flight, 2 per host. Fetching runs on the engine's tokio runtime, off the actor; results come back to the actor as messages.

4.7 Errors on the API, in events and in the UI carry a **category** only: `unreachable`, `timeout`, `blockedAddress`, `lanNotApproved`, `notAnImage`, `tooLarge`, `unsafeSvg`, `tls`, `httpStatus`. Never response bodies, never resolved addresses. The engine's own log lines may record the sanitized URL (scheme, typed host, port and path only), category, HTTP status and hop count, never resolved addresses, userinfo, query strings, fragments or bodies; third-party connect logs are capped at info (`hyper_util=info`, `reqwest=info`), even under a global `RUST_LOG=debug` or `trace`.

4.8 There is **no "fetch this URL" endpoint.** Fetches happen only as a side effect of a link appearing in the show, of show open, or of an explicit refresh of a link already in the show.

### 5. LAN policy A: one-time approval per machine

5.1 A LAN destination (4.3) is fetched only when its `host:port` (host as typed, lower-cased; port explicit or the scheme default) is in the **settings** list `media.lanImageHosts`. Approval is stored **per machine, not per show**: a show written by someone else must not be able to approve LAN hosts on this machine.

5.2 Approving a host only lets the resolver return private-range addresses for that exact `host:port`. Loopback, link-local, multicast and the other always-refused classes stay refused even for an approved host.

5.3 Approving is a settings write through a dedicated route that accepts **only the launch token** (the app on this machine; `SocketCredential::Launch`). Remote scope-token clients get 403 with a plain message telling the operator to approve it on the playout computer. A data PATCH never approves anything, and neither does `PUT /api/v1/settings` from anything but the launch token: that route keeps the stored `media.lanImageHosts` silently for any other credential, so a LAN Settings page round-trips without harm. Removing an approval is a route with the same gate; once a host is removed, later fetches of it are refused again, while copies already saved stay in use and nothing on air changes.

5.4 Blanked at delivery (3.1) means, when there is **no saved copy**: the URL's host is a literal always-refused address or `localhost`, or a literal unapproved LAN address, or the URL's latest fetch attempt on this machine ended in `blockedAddress`, `lanNotApproved`, `notAnImage`, `tooLarge` or `unsafeSvg`. `unreachable`, `timeout`, `tls` and `httpStatus` pass the URL through with the amber warning. Approving the host clears `lanNotApproved` and fetches it, including linked, unpinned literal LAN URLs refused before a fetch was ever attempted. Approval removal stops new fetches from the host; verified saved copies remain in use and nothing on air changes.

### 6. When the engine fetches

6.1 **On entry.** After every show change, the actor compares the links in image fields with the pins and the in-flight set. A link with no pin and no fetch in flight is fetched after **1 s** without a newer change to that field (the data form PATCHes ~100 ms after input, ADR 0140). A newer value for the same field cancels the older pending fetch. Paste, import, duplicate, add-with-defaults and API PATCH hit the same rule, so the API behaves exactly like the UI. A link whose last attempt failed, or whose pin was refused by the 512-copy cap (`pinLimit: true`), is not retried automatically until show open or an explicit refresh. A linked-variable change touching an image key follows the same scheduling rule for the affected items; clock-only or other non-image variable changes do not scan media or rebuild its counts.

6.2 **Show open.** (a) Every pinned file is verified by hashing it; a missing or mismatched file is re-fetched (this is how a moved show gets its images). If the newly fetched bytes hash differently from the pin, the new bytes are used, the old pin becomes `previous`, and the image gets an "image changed since the show was saved" warning. (b) Unpinned links are fetched. (c) Then each pinned URL with an ETag or Last-Modified is revalidated **quietly** with `If-None-Match` / `If-Modified-Since`. A pin with neither validator is verified locally only: no request is made at open, to avoid downloading it on every open; an explicit refresh still makes an unconditional request. A 304 only updates an in-memory "checked at" time (not saved; it would dirty the show on every open). A 200 with different bytes replaces the pin under rule 3.3; a failure keeps the pin. (d) One `media` event with `{summary: MediaSummary}` is emitted after every fetch queued by the pass finishes, including the verify-then-revalidate continuation; if nothing was queued it is emitted immediately. No summary is emitted for a show without web images. A newer show-open or Check-all pass supersedes an unfinished pass: only the newest reports. `MediaSummary` is `{trigger: 'showOpen' | 'checkAll', total, saved, notSaved, blanked, changed, failedKeptCopy}`; counts describe the pass's distinct URLs, `changed` counts different-byte replacements during it, and `failedKeptCopy` counts failed attempts while a copy remains in use. Per-image `media` events remain unchanged.

The show-open completion barrier also covers retained pins that no current field references, because rule 6.2(a) queues their verification too. Only the pass's rundown image links contribute summary counts; unused-pin changes or failures do not inflate them. A superseding Check-all waits for its own links, not unrelated checks from the old open pass.

6.3 **Manual.** "Refresh from link" per field and "Check all links" per show do an unconditional fetch. A failure always keeps the last good copy.

6.4 Nothing runs on a timer during air. Each pin change emits a show event so every client updates. The §4.6 concurrency cap counts the **typed host**, not a redirect target: at most four fetch tasks overall and two for the same typed host. Redirect hops remain guarded individually (§4.4); the per-host cap is scheduling politeness, not a destination-security boundary.

6.5 **Cached Health facts.** The media runtime caches the link/field map and `mediaTotal`, `mediaNotSaved`, `mediaBlanked`. Show edits/open/close and image-linked variable changes rebuild the map; fetch completion, approval changes, refresh and use-previous update counts. `publish_health` only reads cached definitions/counts and current held-instance values; it never runs `linked_images` or `effective_data` or scans the rundown. Clock-only variable changes update link-warning facts without inspecting image fields.

### 7. The media route

`GET`/`HEAD /media/{sha256}.{ext}` on the base router (wherever `/library/` is served), ungated like other renderer assets (ADR 0125), serving only files whose hash and extension match a store file. The path is validated as 64 lowercase hex digits and an extension from the rule 4.5 list. Headers: the sniffed `Content-Type`, `X-Content-Type-Options: nosniff`, `Cache-Control: public, max-age=31536000, immutable`; for SVG also `Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; sandbox`. Hashes are not secrets, and serving them grants no fetch capability.

### 8. API

- `PATCH /api/v1/rundown/items/{itemId}/data` and the edits route behave exactly as the UI (rule 6.1); the existing origin/token gate is unchanged.
- `GET /api/v1/rundown/media` returns `{media: MediaEntry[], notSaved}`. Each distinct web image has `url`, `items`, `state` (`saved`, `fetching`, `notSaved`, `unreachableUsingCopy`, `refused`), `category` (4.7), `copy` (`{src, mediaType, bytes, width, height, fetchedAt}` or null: the verified saved copy air uses; `src` is `/media/<sha256>.<ext>` on the engine origin and is the only copy URL the UI loads), `checkedAt`, `previous` (`{fetchedAt}` or null), `approvalHost` (the typed `host:port` or refused redirect hop's host for `lanNotApproved`, never a resolved address), `blanked`, `changedAtOpen`, `large`, `pinLimit` and `fields: [{item, key, onAir}]`. Optional entry fields are present with null when absent. `changedAtOpen` is engine memory only, cleared by explicit show save or use-previous.
- `fields[].onAir` is null unless an on-air instance holds a dispatched value different from the next CUE/TAKE. Otherwise it is `{held: 'copy' | 'web' | 'none', heldFetchedAt: number | null, next: 'copy' | 'web' | 'none'}`. Delivery classes come from `Origin.data[key]` (a `/media/…` path, an http(s) address or empty) and current delivery. A held copy's time is from its held URL identity's current/previous pin matching the hash; unknown is null. Engine and UI use D64-52 when next is none, D64-51 for web→copy, D64-50 for copy→copy with a known time, otherwise D64-53.
- Usopp §8 checklist: (1) the fields above expose the full state, reason category, copy, check/save times, previous, approval host including redirect hops, delivery, changed/large/cap and on-air facts; (2) rejected bytes (`notAnImage`, `tooLarge`, `unsafeSvg`) without a copy are blanked/red, transport/certificate/HTTP failures without a copy pass through/amber; (3) the round-4 UI package builds Settings → General → Images from your network, so D64-30 keeps its final sentence; (4) removing approval stops new fetches but keeps serving saved copies (D64-41).
- `POST /api/v1/rundown/media/refresh` with `{ "url"?: string }` (absent = all links in the show); `POST /api/v1/rundown/media/use-previous` with `{ "url": string }`. User routes, existing gate. They never take a URL that isn't already in the show (4.8).
- The LAN approval route of rule 5.3 and its removal counterpart, both launch-token-only.
- Health carries the cached `mediaTotal`, `mediaNotSaved` and `mediaBlanked` (§6.5). On-air Health appends media warnings after link warnings: D64-63 for no copy/held-newer, D64-24 plus the single D64-10…18 engine reason table for blanking. Completion events use D64-64/65 with zero clauses omitted, approvals D64-66, and refusals D64-67 once per address per engine session (item + field + reason, never the address).
All in the OpenAPI document with fixtures, as the other routes.

### 9. Scope: today's renderer egress (the hot-link SSRF)

This slice closes the hole **for image fields**: pinned links are served from loopback, refused destinations are blanked (3.1, 5.4), and a hostile show can no longer make the engine reach loopback or link-local through an image field. Two paths stay open and are **explicitly out of scope** here:
- a URL in a non-image field (text, colour) that a graphic loads itself;
- a third-party graphic that builds URLs or fetches live data on its own.
Closing those needs a renderer egress policy: a CEF `CefResourceRequestHandler` that passes the engine origin, serves pinned URLs from the store, and cancels or logs everything else. Its default (block vs allow per show) is Caleb's call, because some third-party OGraf graphics fetch live data. It is a follow-up ADR and slice (report §7, size M), proposed on the card, not built here.

Also out of scope: "Choose file…" copying local files into the same store (report rule 11; needs Caleb/Usopp sign-off), "export show with images", video URLs.

### 10. Tests that must exist (names indicative)

Fetcher, against local test servers with an injected resolver: fetch ok (PNG, SVG); offline/unreachable keeps the last good copy; oversize by stream (lying Content-Length); pixel bomb (header over the cap); wrong type (HTML with `image/png` Content-Type); SVG with `<script>`, with an `on*` handler, with an entity bomb; redirect to loopback, to link-local and to an unapproved LAN address; https→http redirect refused; six redirects refused; **DNS rebinding** (a resolver that answers public then 127.0.0.1 must never connect to loopback); IPv4-mapped loopback refused; LAN host refused until approved, then fetched; no Cookie or Referer header sent.
Delivery, in the actor: CUE/TAKE use `/media/…` when pinned and the URL when not; **on-air no-swap** (pin replaced while on air: Update now, a live typed edit to another field and the recovery re-push all keep the held value; the next TAKE uses the new copy); recovery replay uses the copy with the network off; refused URL blanked with a red warning; undo of a typed edit keeps the pins; "Use previous image" swaps.
Show: v2 → v3 migration; unreferenced pins dropped at save; moved show with missing files re-fetches at open; changed bytes at open warn.
Route: hash/extension validation, headers, SVG CSP.
Source invariant: `effective_data` stays the only OGraf item-data builder (ADR 0174).

## Consequences

- Pinned images survive renderer restarts, recovery and an offline venue; TAKE never waits on the internet.
- The engine becomes an HTTP client on the show LAN. The guard in rules 4–5 is the cost, and it is tested as such.
- Show schema v3: shows saved by this build don't open in older builds.
- The store grows until the "clean unused images" follow-up lands.
- Image fields no longer reach loopback or link-local through the renderer. Other renderer egress stays as today until the follow-up ADR.
- Wording (states, the approval prompt, refresh, "Use previous image", failures, the preflight line) comes from Usopp's approved copy.

## Implementation notes (engine half, card t_8fc1ca06)

Details the rules leave open, settled in code; none of the numbered rules changed.

- **"Verified present" (3.1)** is an open-show fact: the set is cleared on close and before
  an open verification pass. A pin's hash is added once the
  show-open pass hashed its file (6.2a) or the engine wrote it. Delivery reads that set and never
  stats a file, so no I/O runs on a delivery path (3.4). A file deleted mid-session 404s on the
  route until the next open re-fetches it.
- **Held value for restored instances (3.3, 3.5).** The journal holds the data as dispatched, not
  the typed URL, so a restored instance takes the item's current typed URLs as the ones it went
  on with: it never swaps either. A frozen item's recovery re-push lists a held image key as
  pending for nothing; it is excluded there too.
- **Header dimensions (4.5)** are read by a small in-crate reader (PNG, JPEG, GIF, WebP VP8/VP8L/
  VP8X, AVIF `ispe`) rather than a dimension crate, to add no dependency; an SVG without `width`
  / `height` or `viewBox` is recorded as 0 × 0 and the pixel cap does not apply to it.
- **Blanked set (3.1, 5.4; round 2).** Blanking without a copy covers rejected bytes as well as refused addresses; the two blank reasons differ only in their warning words, both red. `state` keeps the ADR's five values: a rejected-bytes link with no copy is `notSaved` with `blanked: true`, an address refusal is `refused`.
- **`changedAtOpen` (8; round 2)** is cleared by `POST /api/v1/shows/save` (an explicit save) and by "Use previous image", not by the autosave debounce, which would clear it a second after the open pass set it.
- **Redirect categories (4.4, 4.7).** An https → http downgrade is `blockedAddress`; a sixth
  redirect, a redirect without `Location` or to a non-http(s) scheme is `httpStatus`. A mixed
  answer whose remaining addresses are all unapproved LAN ones is `lanNotApproved`, so the
  operator sees what to approve; a mix with none left is `blockedAddress`.
- **Fetcher context per hop (4.3).** Each hop builds its own client with a fresh guard resolver,
  so the port, approval and verdict of one hop never leak into another or into a concurrent
  fetch.
- **Test exemption.** Tests run their servers on loopback, which the guard refuses, so a
  `#[cfg(test)]` exemption treats one exact `SocketAddr` as a chosen class (public or LAN). It
  applies only through the injected resolver, never to a literal-IP URL, and does not exist in
  release builds.
- **Pin changes and events (6.4; round 4)** go out as a `media` event kind (`{url, entry}`),
  with `{summary: {trigger, total, saved, notSaved, blanked, changed, failedKeptCopy}}` only at
  pass completion (§6.2d), not as a `show` frame. Clients refetch the media list on every
  media event; a 304 never dirties the show.
- **Fetch-start invalidation (6.4; round 4)** emits one `media` payload `{url}` on each
  actual queue admission, after queue/in-flight state and cached counts are updated. This
  covers the background debounce and internal open/revalidation paths, not just UI actions.
  Duplicate queued/in-flight requests, deferred queue drains and retry ticks do not emit
  another start invalidation. Pin-result `{url, entry}` events remain unchanged; clock-only
  variable changes do not enqueue or invalidate media.
- **Round-4 actor bookkeeping.** Same-byte fetches follow the common queue-drain/Health tail;
  identical-copy URL edits advance the held identity even without an UpdateAction; linked
  image variables schedule the same debounce as edits; literal approvals schedule their
  newly allowed unpinned URLs. Per-show reset and the start of a verification pass discard
  old verified hashes before rechecking, so a damaged copy plus failed refetch is not used.
- **Round-4 Health cache.** `media_runtime/cache.rs` owns resolved field uses, definition-level
  link warnings and cached counts. Publication reads those facts and held instance data only;
  non-image variable controls use a builder view that disables image inspection. The ignored
  `media_health_publish_cost_5000_items` test measures 1,000 publications on 5,000 items / 50 URLs.
- **Round-4 wording.** `playout/media_wording.rs` holds the approved engine copy and one reason
  table. Link-warning values that parse as http(s) addresses use the engine loggable form
  (scheme, host, port and path only; no userinfo, query or fragment). The six unapproved API /
  limit placeholders retain their text with explicit WORDING markers.
- **Round 5.** Each spawned fetch gets a monotonically increasing `u64` ticket that survives
  show reset; the actor discards a completion unless its URL still has that exact in-flight
  ticket, before changing any tracking, pin, verification, count, pass, event or Health state.
  SVG checks additionally refuse the CSS image functions and animated reference targets in
  §4.5, inspect animation values and `cursor`, and keep function-token boundaries intact.
  The UI removes one trailing DNS dot when comparing a typed host with the engine approval
  key, so it selects the existing typed-host wording rather than redirect wording. The media
  route reads and hashes each file together on the blocking pool, without memoisation and
  with unchanged missing/damaged-file responses, headers and HEAD behaviour.
  Approved wording D64-68…80 and §9.1 refusal routing were applied (Caleb, 2026-12-15).
- **Round 6.** Merged main at `6a95ee6`, including the deterministic output fault-test fix
  `0df3742`. R5-N1 checks every CSS rule on both comment forms, retaining token boundaries
  and the existing split-function rejection; R5-N2 checks animation targets by local name,
  independent of prefix. R5-N3 preserves the settings refusal status and surfaces its first
  field error as title/detail for Allow and Remove (D64-72 at the 64-device cap), retaining
  the existing mapping without field errors. R5-N4 adds `warningTone: "warn" | "error"`
  beside each joined Health instance warning, omitted without a warning: any blank-held
  media warning makes the joined note `error`, otherwise it is `warn`. Health renders that
  field without matching warning text; recovery-only notes remain amber. Real handler wire
  samples cover both tones and the omitted case. No timing or recovery thresholds changed.
- **Pin cap (2.4).** `show::limits::MAX_MEDIA_PINS = 512` is refused at load and by
  `store_media_pins`; a 513th fetch result is dropped with a log line and the link stays "not
  saved".
- **Settings shape (5.1, 5.3).** `media.lanImageHosts` is an additive settings section: a document
  without it applies; entries are stored lower-cased `host:port` (IPv6 literals in brackets), at
  most 64, no duplicates. The approval and removal routes accept `host:port` or a link and derive
  the key. `PUT /api/v1/settings` keeps the stored list unless the request carries the launch
  token; a document that omits `media.lanImageHosts` keeps it for any credential, so the only way
  to clear approvals is an explicit empty list from the launch token. `replace-newer` and
  `reapply` take no document from the client. A remote client can read the list through
  `GET /api/v1/settings` (host names, not secrets).
- **Not here (9):** the web UI (waits on Usopp's wording, card t_47902514), the renderer egress
  policy, garbage collection of the store, "Choose file…", export bundles.

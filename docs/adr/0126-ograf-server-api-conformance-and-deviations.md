# 0126. OGraf Server API conformance method and spec deviations

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-06
- **Deciders:** franky (card t_d0d66944, M4 package E; decisions written in the package brief)
- **Related:** PLAN §2.9.1, §7 M4 task 4; ADR 0024, 0026, 0027, 0108 §1/§3, 0123 §10, 0125; `third_party/ograf/v1/specification/open-api/server-api.yaml` (commit 945f8bb, OpenAPI 3.0.3, info.version 1.0.0)

## Context

PLAN §7 M4 task 4 asks for `/ograf/v1` "with a conformance test generated from `server-api.yaml`".
No YAML crate is pinned (PLAN §3) and none may be added. The spec is OpenAPI 3.0.3 whose schemas
reference the vendored JSON schemas (`../json-schemas/graphics/schema.json`,
`https://ograf.ebu.io/v1/specification/json-schemas/…`). Its shapes leave room that noPlayout's
model fills (ADR 0026): renderer = channel, RenderTarget = `{layer}`, graphics = the library.

## Decision

### Conformance method

1. **A committed JSON conversion.** `server-api.json` beside the YAML is a faithful conversion
   generated with macOS system Ruby 2.6.10 (Psych 3.1.0, JSON 2.1.0):
   `ruby -ryaml -rjson -e 'doc = YAML.safe_load(File.read("third_party/ograf/v1/specification/open-api/server-api.yaml")); File.write("third_party/ograf/v1/specification/open-api/server-api.json", JSON.pretty_generate(doc) + "\n")'`.
   YAML 1.1 integer keys (`200:`) become JSON strings (`"200"`); nothing else changes. The
   sibling `server-api.json.sha256` holds the YAML's SHA-256
   (`shasum -a 256 … | awk '{print $1}'`). The README in that folder repeats the commands.
2. **The test** (`http::api_tests::ograf`, run by `cargo test -p noplayout-core`): (a) recomputes
   the YAML's SHA-256 with the pinned `sha2` and fails with "regenerate server-api.json" when it
   differs; (b) walks every path + method of the JSON against the real engine router (the
   playout service over real host-bus actors with a fake page answering results; the Basketball
   fixture through the real library) and asserts each is routed (never a bare 404 or a 405: a
   2xx, or an RFC 7807 problem) and listed in `ograf::PATHS`; (c) validates every fixture-able
   happy path's live response body against the spec's response schema with the pinned
   `jsonschema` 0.63.2 (draft 2020-12): server info, graphics list, one graphic (200 and 404),
   thumbnail 400/404, renderers, one renderer (200 and 404), a render target (200 and 404), a
   renderer custom action (404), load, playAction (200 and 404), updateAction, a custom action,
   stopAction, clear (by filter and all), delete (200 and 404). `$ref`s are resolved within the
   document by placing the response schema at the root with the document's `components`, and
   offline to the vendored JSON schemas through a retriever that maps both the relative
   `../json-schemas/…` and the canonical `https://ograf.ebu.io/…` ids to the files on disk.

### How noPlayout fills the spec's shapes (ADR 0026 made concrete)

3. **Renderers** are the channel slots `"1"`–`"4"` (ADR 0108): `name` is the channel's display
   name, `renderTargetSchema` is `{type: object, properties: {layer: {type: integer, minimum: 1,
   maximum: <layers>}}, required: [layer]}`, `renderTargets` lists every layer `1..=layers` with
   its graphic instances, `renderCharacteristics` carries the channel's format, `customActions`
   is empty (noPlayout defines none; `POST /renderers/{id}/customActions/{x}` is 404). `status`
   reflects Health: a failed/missing renderer or output process, or an NDI sender in error →
   `ERROR`; a process still starting, or a sender waiting/slow/off → `WARNING`; else `OK`.
4. **RenderTarget** is `{layer}` with 1 ≤ layer ≤ 998 and ≤ the channel's layer count; anything
   else (999 reserved for the test pattern, ADR 0092/0108) answers 404 "No RenderTarget found"
   in the spec's terms, as a problem.
5. **Graphics** are the library's. The manifest `id` IS a graphic's identity: a re-import whose
   manifest carries the same `id` is a new version of the same graphic and becomes its current
   version (that is the design, review R-E finding 10). The spec's `graphicId` is nevertheless
   the library's stable id (UUIDv7, ADR 0125 §6): the show model's `graphic.id` is a UUID (ADR
   0117), and a stable public id survives a manifest whose `id` the author later renames (the
   renamed package is then a new graphic). Each version directory carries its graphic id in
   `.graphic-id`, so a rebuilt index keeps the ids saved shows refer to. `GET /graphics/{id}`
   answers the current version's manifest
   under **both `graphic` and `manifest`** (spec bug O13: `manifest` required, `metadata` listed)
   plus `metadata {createdAt, updatedAt}` from the import times. `GraphicListInfo` carries the
   manifest's `thumbnails[]`; `GET …/thumbnail?file=` serves only a file the manifest lists,
   resolved beside the manifest. **Delete is refused 409 while any instance or rundown item uses
   the graphic (any version), `force` or not** (the spec leaves `force` to the server); otherwise
   every version is removed.
6. **Instances** map onto D1's direct instance ops (ADR 0123 §10) and show as "API: <graphic
   name>" on the strip and in the restore offer. `load`'s `graphicId` is the library id; the
   `graphicInstanceId` is the host bus's instance id. Every instance op waits for the graphic's
   result (bounded by 14 s; the engine itself commits a result by 12 s, ADR 0062) and answers
   the spec's `{graphicInstanceId, statusCode, statusMessage?, currentStep?}`; a result with
   `statusCode` ≥ 400 answers **550** (the graphic's method failed) as a problem carrying the
   graphic's status; no result in time is 500. While the channel has no active renderer the op
   is accepted and journalled and answers **202** `{graphicInstanceId, renderer: "restarting"}`
   (ADR 0125 §1). `updateAction/playAction/stopAction/customActions` require the body's
   `graphicInstanceId` to be the one on the body's layer (404 otherwise), and pass that id with
   its generation to the engine as the expected occupancy (ADR 0123 decision 15): a re-take
   between the look-up and the dispatch is refused with 404 "That graphic instance is no longer
   on air.", nothing sent to the new instance. `clear` matches any filter (`renderTarget`,
   `graphicId`, `graphicInstanceId`; all set properties must match) and clears each matched
   layer with the same expectation (a layer re-taken in between is left alone and not listed);
   no filters clears every layer except the reserved one; preloads stay.
7. **Errors** are the `/api/v1` problems (ADR 0125 §1): the spec's `ErrorResponse` fields plus
   `kind` and `errors[]`; its `instance` field is not set. Statuses the spec does not list are
   used where its model has no better answer: 422 for a body that fails validation (missing
   `params`, a custom-action payload failing its schema), 409 for a graphic in use.
8. **Server info** names "noPlayout" with the engine version. `/ograf/v1` and `/ograf/v1/` both
   serve it. The Server API has no upload, events or WebSocket; those are `/api/v1` extensions.

## Consequences and verification

- A spec update is a deliberate change: the hash test fails until the JSON is regenerated and
  the walk fails for any new path until it is routed.
- OpenAPI 3.0.3 schema objects are validated as JSON Schema 2020-12: `example`/`description`
  keywords are ignored, `$ref` siblings apply; the spec's `RenderTargetSchema` `oneOf` accepts
  our schema through its second branch.
- Not verified here: a third-party OGraf controller against the engine; real CEF pages (the
  fake page answers like a graphic, ADR 0123's evidence).

## Alternatives considered

- Parsing the YAML at test time with a hand-written reader: rejected; a partial YAML parser is
  a liability and the conversion is a one-line, recorded command.
- Manifest ids as `graphicId`: rejected; the manifest `id` is the identity the index keys on,
  but the public id stays a UUID (the model's `graphic.id`, stable across a manifest rename).
- Unlisting a deleted graphic and keeping its files (the spec's suggestion without `force`):
  rejected for M4; the in-use refusal protects air and the operator asked to delete.

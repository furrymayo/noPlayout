# Recorded link-impact HTTP fixtures

Copied byte-for-byte from E commit `5229303761dd36574cf53de080f1f8bdf02e11dd`.
These are real API-rig router request/response recordings, not manually assembled U2 responses and not captures from an operational playout installation.

The source test is `http::api_tests::editor_links::link_impact_fixtures_for_the_fields_panel_match_the_real_route` in `crates/noplayout-core/src/http/api_tests/editor_links.rs` at that commit. It drives the real POST route with an editor store/library, rundown and Show links. UUIDs are normalized by E's recorder in first-appearance order for deterministic fixtures. No other payload values are rewritten by U2.

Cases: no show open, linked/resolving, id/kind/choices/deleted break codes, not found (404), invalid request (422). Each JSON retains the exact request and response status/body.

U2 replays every response through its bounded HTTP adapter. Success cases also verify the generated request against the recording. For 404/422, the test replays the captured error envelope; it does not claim the adapter itself sends the recorder's intentionally unknown path or invalid `{}` request.

Source-derived tests remain explicitly labelled only for uncovered null/unresolved, long-detail, malformed/future-code, abort and resource-bound edge cases. The older `panels/testing/link-impact-cases.ts` exports remain temporarily compatible with U1-owned interaction tests; U2's adapter tests no longer use its empty/id/error bodies where these recordings cover them.

Regeneration belongs to E's recording test/commit. The Rust recorder is not merged merely by copying these eight JSON blobs, and U2 makes no fresh recording/generator-run claim. These files are not the frozen A0 contract fixtures under `fixtures/designed/`.

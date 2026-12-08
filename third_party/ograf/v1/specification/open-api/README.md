# OGraf Server API spec (pinned)

- `server-api.yaml`: the upstream file at commit `945f8bb`, byte-identical (see `../../../README.md`).
- `server-api.json`: a faithful JSON conversion of that YAML, generated for the engine's conformance
  test (`crates/noplayout-core/src/http/tests/conformance.rs`, ADR 0126) because no YAML crate is
  pinned. YAML 1.1 integer keys (`200:`) become JSON strings (`"200"`), as JSON requires.
- `server-api.json.sha256`: the SHA-256 of `server-api.yaml` the JSON was generated from. The test
  recomputes it and fails with "regenerate server-api.json" when the YAML changed.

Regenerate (macOS system Ruby 2.6.10, Psych 3.1.0, JSON 2.1.0; run from the repo root):

```sh
ruby -ryaml -rjson -e 'doc = YAML.safe_load(File.read("third_party/ograf/v1/specification/open-api/server-api.yaml")); File.write("third_party/ograf/v1/specification/open-api/server-api.json", JSON.pretty_generate(doc) + "\n")'
shasum -a 256 third_party/ograf/v1/specification/open-api/server-api.yaml | awk '{print $1}' > third_party/ograf/v1/specification/open-api/server-api.json.sha256
```

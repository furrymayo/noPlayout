# Spike results

Raw kit output copied from the reference Macs (M2 mini `m2mini`, second mini `m4mini`), named
`<kit>-<label>-<UTC>…`: labels, never machine names. Before adding or changing anything here run
the publication scanner (ADR 0112) and let it rewrite what it finds; the CI linux lane runs the
same scan and fails on any finding:

    python3 scripts/evidence-scan.py --redact docs/spikes/results/<the new files>
    python3 scripts/evidence-scan.py            # exit 0, no output

Markers you will see in redacted files: `<redacted-token>` (a child's launch token in an engine
log's `hello` line), `<host>` (a machine's name, including inside NDI source names and results
folder paths), `/Users/<user>/`, `<addr>`. The redaction keeps every other byte; `.gz` payloads are
rewritten with no name and mtime 0. Copies of the pre-redaction files remain in git history; that
disposition is Caleb's (ADR 0112).

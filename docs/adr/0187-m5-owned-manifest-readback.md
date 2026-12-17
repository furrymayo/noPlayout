# ADR 0187: Read back the imported manifest on the owned reference listener

Status: proposed (accepted when Caleb approves the PR)
Date: 2026-12-16
Scope: acceptance harness only; parent r22.
Supersedes: ADR 0186's defective API-client manifest read-back implementation, not its identity or import requirements.
Number: next unused number after inspection of all local/remote refs and open worktrees.

## Context

Natural-08 imported the certified ZIP successfully into both owned sources. The
new setup guard then requested the imported `/library/` resource through the
API-only client, which correctly refused a non-`/api/v1/` path before HTTP. The
permissive fake client did not exercise that real boundary. The guard stopped
before any editor reference or pixel judgment. All three selected F4 pairs stay
permanently unjudged; the attempt is closed diagnostic evidence, never resumed.

## Decision

Keep the API-only client's prefix restriction byte-identical. Bind a separate
manifest reader to the exact internal listener already verified as loopback and
owned by the reference engine's PID. It uses only the existing private header in
memory; neither the header nor its value enters receipts or diagnostics.

The reader permits only the exact relative path returned by that control object's
actual successful import: `/library/<64 lowercase hex>/<manifest basename>`.
Reject traversal, additional path components, percent-encoding, query, fragment,
backslash, scheme and authority. Refuse every redirect, including same-origin
redirects, and require the final URL to equal the bound origin plus that path.
Use a no-redirect transport, a 90-second bound and a 4 MiB body cap, and parse the
actual JSON response. A missing reader refuses setup rather than falling back to
the API-only client or to the certified manifest without a live read.

`prepare_reference` continues comparing archive hashes before/after import,
actual program/reference content hashes and URLs, complete live manifest,
document identity and integer revision. Failure stays HARNESS_SETUP_STOP, not an
identity/pixel verdict. Receipts retain explicit before/after and both import
bindings. No capture is permitted until this setup check passes.

Before freezing natural-09, run one real cold setup-only control through the same
owned dumping/reference engine contexts and `prepare_reference`. Do not load a
graphic, trigger dumping, capture pixels, select pairs or run the pixel judge.
Require the setup binding and verified owned cleanup of both sources before
publishing PASS. A failed control stops the round before a new series is frozen.
Preserve all prior diagnostics and ADR 0185's disk/lifetime/compaction rules.

Any guard or adapter that calls an existing client gets a regression through the
real client object, mocking transport rather than replacing the client policy.
The real Client must still reject `/library/` before transport. Retain the
missing/wrong ZIP, document and revision controls, plus correct-reference
coverage; add path, redirect, oversize and missing-reader refusals.

## Verification and rollback

RED/GREEN and live control results are separate evidence: unit transports cannot
qualify native setup, and native setup cannot qualify pixels or NDI. Natural-09
is authorized only after the no-capture control passes, using a new frozen plan
with the unchanged eight fixtures, order, F4 targets and twenty F6 points.

No production router, auth, client-prefix, clock, pump, guard/lead, recovery,
judge, tolerance, deadline or acquisition policy changes. No NDI runtime install,
daemon operation, physical-machine access, staging or KIT READY claim. Rollback
is to withhold push and retain the receipts; an additive revert only if requested,
never history rewriting or repair/resampling of a closed series.

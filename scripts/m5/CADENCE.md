# F6 cadence diagnostics — not acceptance gates

The kit's `cadence-diagnostic.json` keeps the collected Studio hook/ordinary
measurements and a separate Caleb-owned, PENDING physical row. Its `gate` is
false. No cadence number changes a pixel verdict, acquisition rule, renderer
setting, deadline, threshold or recovery decision. No M2 result is inferred from
the Studio. The readiness result ignores this diagnostic row as a gate.

For each natural F6 phase, the hook trace records the decoded identity plus the
actual raw-output incarnation, paint sequence and output-slot timecode. Count
observed distinct `(inc, paintSeq)` values matching the exact fixture, revision,
applied action and segment. Use the first output slot showing each paint.

For the separately declared ordinary (non-hook) F6 run, SHA-256 each complete raw
FILL plane in ordered output slots. Count contiguous hash changes, not unique
image values: A -> B -> A is three observations. Unchanged content can hide new
paints; this is a content-change proxy, not an actual renderer paint counter.

Both rates use `(distinct observations - 1) / (last - first distinct output
slot timecode span)`. Timecodes are 100 ns; gap values are microseconds. The
maximum gap is between consecutive distinct observations. Fewer than two
observations yields a null rate/gap, not zero or PASS. Slot gaps are retained;
consecutive output slot numbers are not assumed.

Each JSON record names its method, observation span, count, rate and maximum gap.
The methods differ; neither their difference nor these rates establish whether
the hook, capture load, host or protected timing path caused a cadence change.
No cause is attributed and nothing is tuned.

Caleb's M2 row is filled only from that machine's actual F6 traces/raw-FILL hash
observations, using these same definitions and retaining source hashes. Until
then, leave `measurements` null and status PENDING. Keep the Studio values separate.
Never copy Studio numbers into the physical row or count the diagnostic as NDI,
co-load, recovery or pixel qualification. The existing launch order and live
profile/M4 boundary remain unchanged.

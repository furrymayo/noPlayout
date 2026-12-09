S1 shell-plan fixture provenance

s1-clock-plan-d8bdc6c.json is a unit fixture, not hardware or API evidence.
It was captured by executing d8bdc6c's dev-ndi-oracle-run.sh and s1b_row function
with the explicit s1_clock_trace.py doubles. The current flag-off scripts must
produce byte-identical canonical command/environment traces and row metadata.
Both an absent flag and S1_CLOCK=0 are exercised. Root paths, process IDs,
loopback authority and the existing test launch credential are normalized;
credential environment fields are never retained. Parallel process trace records
are sorted by role/argv; the separate ordering test preserves event chronology.
The snapshot avoids depending on Git history in shallow CI checkouts.

The unit receiver deliberately reports unitFixtureOnly:true and pass:false.
No mock report is used as local proof of the engine, CEF, NDI or D-038 pacing.
Real local evidence is produced independently with the kit's actual engine and
renderer; the mini is required for NDI and D-038 qualification.

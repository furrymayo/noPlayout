# ADR 0199: Non-blocking stderr and a bounded output-configure K6 window

- Status: Proposed
- Date: 2026-12-18
- Scope: G0 + G2a only; no protocol change

## Context

The K6 investigation completed a 30-minute baseline without K6/K4, followed by a
failure-limited 214-second disk-load prefix with five K6 and five K4. The requested
15-minute disk arm was not completed. All alarms coincided with engine-wide Ping
lateness; the measurement's synchronous stderr instrumentation is the leading
cause, not a proven attribution. The engine's synchronous tracing stderr layer
and children's runtime stderr writes expose the same real blocking mechanism.
The rolling file layer is already non-blocking.

Separately, startup ConfigureOutput took 537/646 ms in the evidence, exceeding
K6's 500 ms silence allowance. Ordinary live reconfiguration was much shorter
(maximum 47 ms in the continuous rename measurements). Moving configure onto
another thread is not justified by that evidence.

Caleb approved building G0 + G2a and a subsequent discriminator. This record is
not approval to merge, deploy, change physical acceptance or waive prior faults.

## Decision

### G0: one std-only stderr mechanism in all three processes

`noplayout-proto::stderr` owns a per-process bounded `sync_channel` of 1024 lines
and a dedicated sink-writing thread. Producers format complete lines and use
`try_send`; a full/disconnected queue drops the line and increments an atomic
cumulative counter. The engine tracing layer implements MakeWriter over this
same transport; output and renderer runtime diagnostics use `stderr_line!` or
its already-formatted record entry point. No external dependency is added.

A burst is the full-queue/backlog interval ending when the accepted queue drains.
The writer emits one aggregate lost-line indication then, counting losses since
the previous indication; it never emits one diagnostic for every rejected line.
The engine also reports an increased cumulative counter directly to the existing
non-blocking file writer, at most once per second, never back through stderr.
Accepted lines retain FIFO order and their original text, including newlines.
The stderr worker is detached: a blocked sink must not hold producer or process
shutdown. As with other asynchronous logs, abrupt exit can lose queued lines.
Fatal/early-return diagnostics and pre-loop option/priority errors stay synchronous.

### G2a: configure grace is per output incarnation and bounded from send

The output state records `configure_sent: Option<Instant>` and an in-flight count
`configure_inflight` at both configure send sites: startup/after every respawn, and
the live reconfigure/rollback wait path. Only a successful ConfigureOutput send
counts: it increments the count and moves the marker to that send's time, so the
marker always holds the latest send. A failed send marks nothing. Each
OutputConfigured from that output (ack or nack) decrements the count, saturating
at zero, and the marker is cleared only when every sent configure has been
answered. The output's control thread runs configures in order, so a live Apply
sent during a still-running startup or respawn configure queues behind it; the
earlier configure's acknowledgement must not end the later one's grace (review
t_f6adc13b, F1). The existing correlated acknowledgement check remains separate
and unchanged. A new output incarnation starts with no marker and a zero count.

For K6 only, while the marker is present and its age is at most 2500 ms, the Pong
silence deadline is 2500 ms: output `REBUILD_DRAIN` (1500 ms) + 1000 ms. A source
contract test detects drift between those constants. Past 2500 ms since send,
normal 500 ms K6 applies even if OutputConfigured never arrives. The cap runs from
the latest send whatever the in-flight count: queued configures do not add to it,
and a lost acknowledgement (a count that never reaches zero) cannot extend grace
past 2500 ms after the latest send. The fresh-output
500 ms age gate stays in place. A continuously hung configure is therefore caught
with Pong age greater than 2.5 s, by the next 100 ms supervisor tick (normally no
later than 2.6 s); scheduler lateness is not a guarantee of a strict wall-clock bound.

“Live reconfigure stays on the current path” means configure still executes on
the output control thread, exactly as before. Grace applies to **every** in-flight
ConfigureOutput: startup, post-respawn and live, including rollback. This does not
implement G2b. Only a feature-gated configure-sleep fault hook is added to that
path for the real-output regression; it neither runs nor accepts the environment
hook in an ordinary feature-disabled build, and adds no per-frame delay line.

K4, K3a/K3b, K5, heartbeat/beat deadlines, STARTUP_BOUND, UI_LATENCY_LIMIT,
configure-ack timeout (5 s) and loop guards are unchanged. No Ping-sent-time tracking
(G1) is added. Operator wording, including K6's “the output process exited”, and
the IPC wire shape/version are unchanged.

## Verification

T1 uses the real engine child-heartbeat tasks, the real supervisor and real fake
child processes over real IPC. Its injected stderr sink acknowledges its first
write (`entered`) and then blocks every write on a release latch rather than a
sleep. Once the sink has entered, the test holds it for a 3 s window and checks
at the window's end that the sink is still held with no write completed. Over
that window it requires counts of progress, not wall-clock gaps: at least 10
engine-runtime log calls returned and passed the stderr layer, at least 10 Ping
receipts in the real output child and at least 10 renderer Ping→Pong round trips
processed by the engine, against a nominal 30 at the 100 ms heartbeat. It also
requires zero K4/K6 records and zero output restarts under the unchanged product
deadlines. A drop guard and a watchdog always open the latch; a watchdog release
fails the test. A synchronous-stderr mutant (writer called on the producing
thread) and the pre-G0 base both fail T1 on that progress assertion, and the
result is the same with the test process itself SIGSTOPped for 300 ms mid-window:
the head stays green and the mutant stays red. The largest gap between output
Ping receipts is printed as a non-gating diagnostic, because it includes host
scheduling, IPC and receipt I/O. T9 proves the heartbeat cadence policy under
paused Tokio time, with the real heartbeat task and a real fake child: one Ping
at launch, none before 100 ms of runtime time, one per 100 ms, and a single late
Ping after a 1050 ms stall with the next one 100 ms after it (no backlog burst,
no grid realignment). Burst, Skip and 50 ms interval mutants each make T9 RED.
T2 drives the real output's control loop against pipe-backed stderr drained by a
600 ms sink, with enough runtime logs per round to force backpressure, and
asserts Ping intervals below 200 ms; its synchronous control fails.
T3 proves producer bounded time, exact queue overflow, accepted-line order and
one aggregate indication. T4 covers a blocking 900 ms configure at startup, live
and post-respawn. T5 proves exact 2499/2501/2600 ms policy boundaries and a real
output hanging 3000 ms under fault-inject. Only that real-process observation has
a stated 2.9 s scheduler/IPC tolerance; the deterministic policy has no tolerance.
T6 checks 499/501 ms normal boundaries, ack clearing, and missing-ack absolute
expiry after a late last Pong. T7 keeps renderer K4 at its 500 ms rule while an
output configure is in flight. T8 sends a live Apply straight after `add`, while
the startup 900 ms configure still runs, and asserts the Apply succeeds with no
output restart. State tests assert that a failed startup/respawn send opens no
grace and adds no count, and that grace ends only when every sent configure is
answered (ack or nack, no underflow). Product mutations M1–M11 each make a
regression RED: M9 (clear the marker on any OutputConfigured) turns T8 RED; M10
(drop the 2.5 s cap, keeping the count) turns T6's missing-ack test RED; M11 (mark
on a failed startup/respawn send) turns the failed-send state test RED.

## Consequences and limits

- Lossy stderr protects heartbeat, control, pacer and renderer threads from sink
  backpressure, at the cost of missing diagnostics under pressure or at exit.
- Configure windows intentionally mask output Pong silence for up to 2.5 s;
  a hung rebuild is detected later than ordinary silence. The absolute cap limits
  that risk, including when the acknowledgement is lost.
- This does not establish a natural production false-recycle rate, prove that the
  instrumentation caused every observed alarm, or replace physical picture/receiver
  acceptance. The independent post-build review and M2 discriminator remain gated.
- Reverting this feature branch restores synchronous stderr and the previous 500 ms
  configure behaviour; no settings/protocol/data migration is involved.

## Alternatives

- G1 (per-child Ping-sent-time/self-lateness accounting): deferred until the
  discriminator (card t_4617c89f) establishes a remaining need; no G1 here.
- G2b (configure off the control thread / progress protocol): rejected on current
  measurements; live reconfigure did not justify that complexity or a protocol bump.
- Globally widening K6 or K4: rejected; ordinary hang detection stays unchanged.
- Unbounded configure grace: rejected; a lost acknowledgement must not mask failure.

## Number allocation

All open PR branch trees were checked before allocation: the highest present ADR
was 0198 (0196 packaging, 0197 release, 0198 soak). 0199 was free on those trees.

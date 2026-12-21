"""Receiver-contract rehearsals for the soak driver (review t_4a92ebcd F1).

A stand-in receiver obeys the strict oracle's documented contract: it receives
the driver's own argv, writes one `--stream` JSON line per FILL, takes
`warmup + frames` fills from the first readable one on, writes the
`NOPLAYOUT_ORACLE_FRAMES_OUT` sidecar (`arrivalUs` on the watcher's clock:
CLOCK_UPTIME_RAW on macOS) for the judged fills, then exits. The driver's real
`receiver_command`, `wait_receiver_ready`, `ready_evidence`,
`receiver_window_step` and `coverage` run against it in the drive loop's shape
(50 ms tick, window closed at the first tick at or after the schedule's end).

The receiver must outlast the schedule: no "Receiver exited before schedule
finished" from a healthy capture, and its last judged arrival lands after the
schedule's end by a margin, not by luck. The virtual-clock sweep is
deterministic; the real-time rehearsal is one short trial with a ~0 ms
teardown. Synthetic; proves driver timing wiring only, never NDI or physical
qualification.
"""
import csv
import json
import os
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'lib'))
import s1_common as common
runner = common.load('test_soak_rehearsal_runner', 'scripts/lib/soak-run.py')

PERIOD_NS_NUM = 1001 * 10 ** 9  # frame period = PERIOD_NS_NUM / 60000 ns
# The receiver's capture must end at least this long after the schedule's end.
# Without a tail it ends a few tens of milliseconds before it on every healthy
# run (the epoch starts after the warm-up was seen).
OUTLAST_US = 1_000_000


def fill_ns(t0, i):
    return t0 + i * PERIOD_NS_NUM // 60000


def stream_line(i, readable, at):
    return json.dumps({'plane': 'fill', 'arrivalNs': at, 'tc': i,
                       'a': 7 if readable else None, 'b': None,
                       'probe': None, 'alphaN': None}) + '\n'


class VirtualClock:
    def __init__(self):
        self.ns = 10 ** 12

    def monotonic(self):
        return self.ns / 1e9

    def advance(self, seconds):
        self.ns += int(round(seconds * 1e9))


class VirtualReceiver:
    """The oracle contract on a virtual clock: fills every frame period after
    `find`, `lead_in` unreadable lead-in fills, exit `teardown` after the last
    of its `warmup + frames` fills."""

    def __init__(self, clock, argv, sidecar, lead_in, find_s, teardown_s):
        opts = dict(zip(argv[2::2], argv[3::2]))
        self.clock, self.sidecar, self.lead_in = clock, sidecar, lead_in
        self.stream = Path(opts['--stream'])
        self.warmup, self.frames = int(opts['--warmup']), int(opts['--frames'])
        self.t0 = clock.ns + int(round(find_s * 1e9))
        self.last = lead_in + self.warmup + self.frames - 1
        self.exit_ns = fill_ns(self.t0, self.last) + int(round(teardown_s * 1e9))
        self.written = 0
        self.stream.write_text('')

    def emit(self):
        with self.stream.open('a') as stream:
            while self.written <= self.last and fill_ns(self.t0, self.written) <= self.clock.ns:
                i = self.written
                stream.write(stream_line(i, i >= self.lead_in, fill_ns(self.t0, i)))
                self.written += 1

    def poll(self):
        if self.clock.ns < self.exit_ns:
            return None
        if not self.sidecar.exists():
            with self.sidecar.open('w', newline='') as out:
                writer = csv.writer(out)
                writer.writerow(['frame', 'tcUs', 'n', 'sUs', 'lagUs', 'arrivalUs'])
                for k, i in enumerate(range(self.lead_in + self.warmup, self.last + 1)):
                    writer.writerow([k, 0, '', '', '', fill_ns(self.t0, i) // 1000])
        return 0


def virtual_run(tmp, seconds, post_ready_s, teardown_s, tick_extra_s, find_s, lead_in=30):
    """One driver run on the virtual clock; returns coverage() for it. The
    ready poll advances 50 ms per sleep; `post_ready_s` stands for the work
    between the gate and the epoch, `tick_extra_s` for loop work per tick."""
    clock = VirtualClock()
    stream, sidecar = tmp / 'stream.jsonl', tmp / 'frames.csv'
    argv = runner.receiver_command(Path('noplayout-oracle'), 'SRC', stream, seconds)
    rx = VirtualReceiver(clock, argv, sidecar, lead_in, find_s, teardown_s)

    def sleep(s):
        clock.advance(s)
        rx.emit()

    with patch.object(runner.time, 'monotonic', clock.monotonic), \
         patch.object(runner.time, 'sleep', sleep), \
         patch.object(runner.common.driver, 'watch_clock_ns', lambda: clock.ns):
        runner.wait_receiver_ready(rx, stream, threading.Event())
        clock.advance(post_ready_s)
        rx.emit()
        runner.ready_evidence(stream)
        start_ns, start = clock.ns, clock.monotonic()
        end_ns = None
        while True:
            end_ns, done = runner.receiver_window_step(clock.monotonic() - start, seconds, rx, end_ns)
            if done:
                break
            clock.advance(0.05 + tick_extra_s)
    return runner.coverage(sidecar, start_ns, end_ns, seconds)


class VirtualClockSweep(unittest.TestCase):
    def check(self, cov):
        self.assertTrue(cov['ok'], cov)
        outlast = cov['lastArrivalUs'] - cov['scheduleEndUs']
        self.assertGreaterEqual(outlast, OUTLAST_US,
                                'receiver capture ended %d us after the schedule end' % outlast)

    def test_receiver_outlasts_schedule_across_harness_latencies(self):
        for post_ready in (0.0, 0.017, 0.07, 0.3):
            for teardown in (0.0, 0.1):
                for tick_extra in (0.0, 0.04):
                    for find in (0.5, 0.53):
                        case = dict(post_ready_s=post_ready, teardown_s=teardown,
                                    tick_extra_s=tick_extra, find_s=find)
                        with self.subTest(**case), tempfile.TemporaryDirectory() as tmp:
                            try:
                                cov = virtual_run(Path(tmp), 60, **case)
                            except common.Failure as error:
                                self.fail('false incomplete run: %s' % error)
                            self.check(cov)

    def test_two_hour_run_outlasts_schedule(self):
        with tempfile.TemporaryDirectory() as tmp:
            try:
                cov = virtual_run(Path(tmp), 7200, post_ready_s=0.07, teardown_s=0.0,
                                  tick_extra_s=0.0, find_s=2.0)
            except common.Failure as error:
                self.fail('false incomplete run: %s' % error)
        self.check(cov)
        self.assertGreaterEqual(cov['frames'], 431569)


FAKE_RECEIVER = r'''
import csv, json, os, sys, time
assert sys.argv[1] == 'receive', sys.argv
opts = dict(zip(sys.argv[2::2], sys.argv[3::2]))
assert opts['--rate'] == '60000/1001', opts
warmup, frames = int(opts['--warmup']), int(opts['--frames'])
lead_in = int(os.environ['FAKE_LEAD_IN'])
sidecar = os.environ['NOPLAYOUT_ORACLE_FRAMES_OUT']
period = 1001 / 60000

def now_ns():  # the watcher's clock, as show-driver.watch_clock_ns
    if sys.platform == 'darwin':
        return time.clock_gettime_ns(time.CLOCK_UPTIME_RAW)
    if sys.platform.startswith('linux'):
        return time.clock_gettime_ns(time.CLOCK_MONOTONIC)
    return time.monotonic_ns()

stream = open(opts['--stream'], 'w')
time.sleep(float(os.environ['FAKE_FIND_S']))
due, i, fills = time.monotonic(), 0, []
while len(fills) < warmup + frames:
    due += period
    time.sleep(max(0.0, due - time.monotonic()))
    at = now_ns()
    readable = i >= lead_in
    stream.write(json.dumps({'plane': 'fill', 'arrivalNs': at, 'tc': i,
                             'a': 7 if readable else None, 'b': None,
                             'probe': None, 'alphaN': None}) + '\n')
    stream.flush()
    if readable or fills:
        fills.append(at)
    i += 1
with open(sidecar, 'w', newline='') as out:
    writer = csv.writer(out)
    writer.writerow(['frame', 'tcUs', 'n', 'sUs', 'lagUs', 'arrivalUs'])
    for k, at in enumerate(fills[warmup:]):
        writer.writerow([k, 0, '', '', '', at // 1000])
print(json.dumps({'pass': True}))
'''


class RealTimeRehearsal(unittest.TestCase):
    def test_fake_receiver_with_zero_teardown_outlasts_schedule(self):
        seconds = 2
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            fake = tmp / 'fake-oracle.py'
            fake.write_text(FAKE_RECEIVER)
            stream, sidecar = tmp / 'receiver-stream.jsonl', tmp / 'frames.csv'
            argv = runner.receiver_command(Path('noplayout-oracle'), 'SRC (ch1)', stream, seconds)
            env = runner.oracle_environment(sidecar)
            env.update(FAKE_LEAD_IN='30', FAKE_FIND_S='0.2')
            rx = subprocess.Popen([sys.executable, str(fake)] + argv[1:], env=env,
                                  stdout=subprocess.DEVNULL)
            interrupted, failure = threading.Event(), None
            start_ns = end_ns = None
            try:
                runner.wait_receiver_ready(rx, stream, interrupted)
                runner.ready_evidence(stream)
                start_ns = common.driver.watch_clock_ns()
                start = time.monotonic()
                while True:
                    end_ns, done = runner.receiver_window_step(time.monotonic() - start,
                                                               seconds, rx, end_ns)
                    if done:
                        break
                    interrupted.wait(.05)
            except common.Failure as error:
                failure = str(error)
            finally:
                if rx.poll() is None:
                    rx.kill()
                rx.wait(timeout=30)
            self.assertIsNone(failure, 'false incomplete run with a 0 ms receiver teardown')
            self.assertEqual(rx.returncode, 0)
            cov = runner.coverage(sidecar, start_ns, end_ns, seconds)
        self.assertTrue(cov['ok'], cov)
        outlast = cov['lastArrivalUs'] - cov['scheduleEndUs']
        self.assertGreaterEqual(outlast, OUTLAST_US,
                                'receiver capture ended %d us after the schedule end' % outlast)


if __name__ == '__main__':
    unittest.main()

"""Driver-level coverage-to-verdict regressions (PR42 review t_c619a116 rework).

The receiver's discovery, lead-in and declared 120-frame warm-up must be aligned
with the measured schedule: every qualifying scripted interval must be fully
covered, a missing beginning or end exposure yields needs review, and extra late
frames cannot replace a missing prefix. Synthetic frames are never physical
acceptance.
"""
import csv
import json
import math
import os
import tempfile
import threading
import time
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'lib'))
import s1_common as common
import soak
runner = common.load('test_soak_coverage_runner', 'scripts/lib/soak-run.py')

RATE_NUM, RATE_DEN = 60000, 1001
PERIOD_US_NUM = RATE_DEN * 1_000_000  # frame period, in microsecond numerators


def write_arrivals(arrivals_us):
    fd, name = tempfile.mkstemp(prefix='soak-cov-', suffix='.csv')
    with os.fdopen(fd, 'w', newline='') as stream:
        writer = csv.writer(stream)
        writer.writerow(['frame', 'tcUs', 'n', 'sUs', 'lagUs', 'arrivalUs'])
        for i, arrival in enumerate(arrivals_us):
            writer.writerow([i, 0, '', '', '', arrival])
    return Path(name)


def judge_from_coverage(arrivals_us, start_ns, end_ns, seconds):
    """The driver's exact wiring: coverage() over the arrival sidecar, its gap
    folded into run errors, then soak.verdict over clean samples and report."""
    path = write_arrivals(arrivals_us)
    try:
        cov = runner.coverage(path, start_ns, end_ns, seconds)
    finally:
        os.unlink(path)
    errors = [] if cov['ok'] else ['oracle coverage gap']
    clean_samples = [{'elapsed': t, 'errors': [],
                      'health': {'channels': [{'id': '1', 'frames': {
                          'dropped': 0, 'pair_partial': 0}}]},
                      'processes': [{'pid': 20, 'role': 'engine',
                                     'identity': 'start-A', 'rssKiB': 1000}],
                      'swapUsedBytes': 100, 'pressure': 1}
                     for t in range(seconds + 1)]
    clean_oracle = {'pass': True, 'mode': 'A', 'repeatBar': 'zero',
                    'frames': len(arrivals_us), 'repeats': 0, 'skips': 0,
                    'tears': 0, 'keyMismatch': 0, 'timecodeErrors': 0,
                    'receiver': {'arrivalGaps': 0, 'keyArrivalGaps': 0,
                                 'incomplete': False}}
    result = soak.verdict(clean_samples, clean_oracle, True and not errors, seconds)
    return cov, result


def declared_rate_arrivals(first_us, count):
    """Strictly increasing arrivals at the declared 60000/1001 rate."""
    return [first_us + (i * PERIOD_US_NUM) // RATE_NUM for i in range(count)]


class CoverageVerdictTests(unittest.TestCase):
    def test_delayed_start_missing_prefix_never_passes(self):
        # The t_c619a116 counterexample: 431,569 strictly increasing 59.94-fps
        # arrivals begin 60 s after the schedule epoch and finish inside the
        # bounded grace, so the driver reads the window end only after the
        # receiver has exited. A clean sample series plus an otherwise clean
        # receiver report must NOT yield PASS.
        seconds = 7200
        requested = math.ceil(seconds * RATE_NUM / RATE_DEN)
        self.assertEqual(requested, 431569)
        arrivals = declared_rate_arrivals(60_000_000, requested)
        end_ns = (arrivals[-1] + 1_000) * 1000  # driver clock read after receiver exit
        cov, result = judge_from_coverage(arrivals, 0, end_ns, seconds)
        self.assertFalse(cov['ok'])
        self.assertEqual(result['verdict'], 'needs review')

    def test_missing_tail_with_full_count_never_passes(self):
        # Boundary regression: a receiver whose capture ended ~66 s before the
        # schedule end, while still reporting the full judged count (a denser
        # early stretch keeps the count at the requested number), must not
        # qualify. The product's timecode step check is a separate bar; this
        # pins the driver's window rule.
        seconds = 7200
        requested = math.ceil(seconds * RATE_NUM / RATE_DEN)
        dense = 7913  # frames at twice the declared rate; tail lands ~66 s early
        tail = requested - dense
        arrivals = [(i * PERIOD_US_NUM) // (2 * RATE_NUM) for i in range(1, dense + 1)]
        base = arrivals[-1]
        arrivals += [base + (j * PERIOD_US_NUM) // RATE_NUM for j in range(1, tail + 1)]
        self.assertEqual(len(arrivals), requested)
        self.assertTrue(7_133_000_000 < arrivals[-1] < 7_135_000_000, arrivals[-1])
        end_ns = seconds * 1_000_000_000  # window closes at the schedule end
        cov, result = judge_from_coverage(arrivals, 0, end_ns, seconds)
        self.assertFalse(cov['ok'])
        self.assertEqual(result['verdict'], 'needs review')

    def test_aligned_clean_control_passes(self):
        # Aligned receiver: the epoch starts after the declared warm-up is
        # consumed, so the first judged frame arrives one frame period after the
        # epoch; the requested judged-slot count ends ~50 ms after the schedule
        # end (the receiver's own exact-count finish). The closed window must
        # qualify this control as PASS with clean samples and report.
        seconds = 7200
        requested = math.ceil(seconds * RATE_NUM / RATE_DEN)
        arrivals = declared_rate_arrivals(PERIOD_US_NUM // RATE_NUM, requested)
        end_ns = seconds * 1_000_000_000  # window closes at the schedule end
        cov, result = judge_from_coverage(arrivals, 0, end_ns, seconds)
        self.assertTrue(cov['ok'])
        self.assertEqual(result['verdict'], 'PASS')

    def test_extra_late_frames_cannot_replace_missing_prefix(self):
        # The delayed start of the counterexample, but the receiver keeps going
        # past the schedule and reports extra frames beyond the requested count:
        # the excess cannot replace the 60 s of unobserved prefix.
        seconds = 240
        requested = math.ceil(seconds * RATE_NUM / RATE_DEN)
        arrivals = declared_rate_arrivals(60_000_000, requested + 600)
        end_ns = (arrivals[-1] + 1_000) * 1000
        path = write_arrivals(arrivals)
        try:
            cov = runner.coverage(path, 0, end_ns, seconds)
        finally:
            os.unlink(path)
        self.assertGreaterEqual(cov['frames'], requested)
        self.assertFalse(cov['ok'])

    def test_short_count_never_passes(self):
        seconds = 7200
        requested = math.ceil(seconds * RATE_NUM / RATE_DEN)
        arrivals = declared_rate_arrivals(0, requested - 1)
        end_ns = (arrivals[-1] + 1_000) * 1000
        cov, result = judge_from_coverage(arrivals, 0, end_ns, seconds)
        self.assertFalse(cov['ok'])
        self.assertEqual(result['verdict'], 'needs review')

    def test_non_monotone_arrivals_still_rejected(self):
        path = write_arrivals([1_000, 2_000, 2_000, 3_000])
        try:
            with self.assertRaises(ValueError):
                runner.coverage(path, 0, 10_000_000_000, 240)
        finally:
            os.unlink(path)

    def test_empty_sidecar_is_not_ok(self):
        path = write_arrivals([])
        try:
            cov = runner.coverage(path, 0, 10_000_000_000, 240)
        finally:
            os.unlink(path)
        self.assertFalse(cov['ok'])
        self.assertIsNone(cov['firstArrivalUs'])


class ReadyGateTests(unittest.TestCase):
    """The pre-epoch ready gate: the schedule may not start until the receiver's
    declared warm-up is consumed on its --stream log."""

    class Rx:
        def __init__(self, code=None):
            self.code = code

        def poll(self):
            return self.code

    class Clock:
        def __init__(self):
            self.t = 0.0

        def __call__(self):
            return self.t

    def write_stream(self, path, readable, lead_in=3, trailing_partial=False):
        lines = []
        for i in range(lead_in):
            lines.append(json.dumps({'plane': 'fill', 'arrivalNs': i, 'tc': 0,
                                     'a': None, 'b': None, 'probe': None, 'alphaN': None}))
        for i in range(readable):
            lines.append(json.dumps({'plane': 'fill', 'arrivalNs': 1000 + i, 'tc': 0,
                                     'a': 123, 'b': 456, 'probe': None, 'alphaN': 9}))
        text = '\n'.join(lines) + '\n'
        if trailing_partial:
            # The in-flight line sits on its own line, without its newline yet.
            text += json.dumps({'plane': 'fill', 'arrivalNs': 99999,
                                'tc': 0, 'a': 7, 'b': None, 'probe': None,
                                'alphaN': None})
        path.write_text(text)

    def run_gate(self, stream, code=None, limit=None):
        clock = self.Clock()
        patches = [patch.object(runner.time, 'monotonic', clock),
                   patch.object(runner.time, 'sleep',
                                lambda _s: setattr(clock, 't', clock.t + 0.05))]
        for p in patches:
            p.start()
        if limit is not None:
            patches.append(patch.object(runner, 'READY_LIMIT', limit))
            patches[-1].start()
        try:
            return runner.wait_receiver_ready(self.Rx(code), stream, threading.Event())
        finally:
            for p in patches:
                p.stop()

    def test_ready_after_declared_warmup_counts_readable_fills_only(self):
        with tempfile.TemporaryDirectory() as tmp:
            stream = Path(tmp) / 'stream.jsonl'
            self.write_stream(stream, readable=runner.WARMUP_FRAMES, lead_in=3)
            waited = self.run_gate(stream)
        self.assertGreaterEqual(waited, 0.0)

    def test_receiver_exit_before_ready_raises_with_exit_code(self):
        with tempfile.TemporaryDirectory() as tmp:
            stream = Path(tmp) / 'stream.jsonl'
            stream.write_text('')
            with self.assertRaises(common.Failure) as caught:
                self.run_gate(stream, code=3)
        self.assertIn('Receiver exited before schedule finished', str(caught.exception))
        self.assertIn('3', str(caught.exception))

    def test_ready_deadline_raises(self):
        with tempfile.TemporaryDirectory() as tmp:
            stream = Path(tmp) / 'stream.jsonl'
            self.write_stream(stream, readable=100)
            with self.assertRaises(common.Failure) as caught:
                self.run_gate(stream, limit=0.2)
        self.assertIn('warm-up', str(caught.exception))

    def test_partial_final_line_is_not_misread(self):
        with tempfile.TemporaryDirectory() as tmp:
            stream = Path(tmp) / 'stream.jsonl'
            self.write_stream(stream, readable=119, trailing_partial=True)
            clock = self.Clock()
            calls = {'sleeps': 0}

            def on_sleep(_s):
                setattr(clock, 't', clock.t + 0.05)
                calls['sleeps'] += 1
                if calls['sleeps'] == 1:
                    with stream.open('a') as handle:
                        handle.write('\n')  # complete the in-flight line
            with patch.object(runner.time, 'monotonic', clock), \
                 patch.object(runner.time, 'sleep', on_sleep):
                waited = runner.wait_receiver_ready(self.Rx(), stream, threading.Event())
        # First poll must not count the partial line; the retry after the line
        # completes reports ready exactly one poll cycle later.
        self.assertEqual(calls['sleeps'], 1)
        self.assertEqual(waited, 0.05)


if __name__ == '__main__':
    unittest.main()

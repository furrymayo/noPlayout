#!/usr/bin/env python3
"""Frame/state synchronization controls; synthetic observations, never acceptance evidence."""
import importlib.util
import json
from pathlib import Path
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / 'scripts/lib'))
spec = importlib.util.spec_from_file_location('show_driver_sync_test', ROOT / 'scripts/lib/show-driver.py')
assert spec is not None and spec.loader is not None
driver = importlib.util.module_from_spec(spec)
spec.loader.exec_module(driver)


class FrameSyncTests(unittest.TestCase):
    def sample(self, pictures, changed=False):
        state = {'channels': {'1': {'onAir': []}}}
        current = {'channels': {'1': {'onAir': [{'layer': 1}]}}} if changed else state
        api = SimpleNamespace(port=0, token='synthetic-test-only', call=lambda *_: current)
        judged = []
        def judge(_state, _ch, image, *_args):
            judged.append(image)
            if image != b'right':
                raise RuntimeError('wrong picture')
            return {'baselineMatch': {'lowerThird': 1.0}}
        pictures = iter(pictures)
        first = True
        def frames(*_args):
            nonlocal first
            # Every capture discards its initial relay cache; share the sequence of
            # genuinely fresh frames across the half-second-separated captures.
            try:
                yield next(pictures) if first else b'cached'
                first = False
                yield next(pictures)
            except StopIteration:
                raise RuntimeError('wrong picture: no fresh matching frames') from None
        clock = [0.0]
        def sleep(seconds):
            clock[0] += seconds
        with tempfile.TemporaryDirectory(prefix='frame-sync-test-') as directory:
            out = Path(directory)
            with patch.object(driver.probe, 'program_frames', frames), \
                 patch.object(driver.probe, 'decode', lambda path: path.read_bytes()), \
                 patch.object(driver.probe, 'baseline_fraction', lambda a, b, _: float(a == b)), \
                 patch.object(driver, 'pixel_plan', return_value=({'graphic': (0, 0, 1, 1)}, {'graphic': 'drawn'}, [])), \
                 patch.object(driver, 'reference_specs', return_value=[]), \
                 patch.object(driver, 'check_references', return_value={}), \
                 patch.object(driver.time, 'monotonic', lambda: clock[0]), \
                 patch.object(driver.time, 'sleep', sleep), \
                 patch.object(driver, 'channel_pixels', judge):
                if changed:
                    driver.settled_capture(api, state, '1', out, 'C1', None)
                result = driver.sample_pixels(api, state, '1', out, 'C1', None)
            trace = json.loads((out / 'C1-ch1-frame-sync.json').read_text())
            self.assertEqual(judged[-2:], [b'right', b'right'])
            return result, trace

    def test_waits_for_two_matching_fresh_frames_after_wrong_picture(self):
        (image, measured), trace = self.sample([b'cached', b'wrong', b'wrong', b'right', b'right'])
        self.assertEqual(image, b'right')
        self.assertEqual(measured['freshMatchingFrames'], 2)
        self.assertEqual([t['matched'] for t in trace], [False, True])
        self.assertEqual(trace[-1]['freshMatchingFrames'], 2)
        self.assertGreaterEqual(measured['settleMatch']['graphic'], .99)
        self.assertEqual(measured['settleIntervalMinimumSeconds'], .5)

    def test_stable_wrong_picture_is_never_accepted(self):
        with self.assertRaisesRegex(RuntimeError, 'wrong picture'):
            self.sample([b'cached'] + [b'wrong'] * 10)

    def test_single_matching_transient_does_not_pass(self):
        with self.assertRaisesRegex(RuntimeError, 'wrong picture'):
            self.sample([b'cached', b'right', b'wrong', b'right'])

    def test_cached_matching_picture_does_not_count_as_fresh(self):
        with self.assertRaises(RuntimeError):
            self.sample([b'right', b'right'])

    def test_changed_engine_state_refuses_even_correct_pixels(self):
        with self.assertRaisesRegex(driver.Failure, 'state changed'):
            self.sample([b'cached', b'right', b'right'], changed=True)


if __name__ == '__main__':
    unittest.main()

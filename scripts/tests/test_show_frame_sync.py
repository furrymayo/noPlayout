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
        def judge(_state, _ch, image, *_args):
            if image != b'right':
                raise RuntimeError('wrong picture')
            return {'baselineMatch': {'lowerThird': 1.0}}
        def frames(*_args):
            yield from pictures
        with tempfile.TemporaryDirectory(prefix='frame-sync-test-') as directory:
            out = Path(directory)
            with patch.object(driver.probe, 'program_frames', frames), \
                 patch.object(driver.probe, 'decode', lambda path: path.read_bytes()), \
                 patch.object(driver, 'channel_pixels', judge):
                result = driver.sample_pixels(api, state, '1', out, 'C1', None)
            trace = json.loads((out / 'C1-ch1-frame-sync.json').read_text())
            return result, trace

    def test_waits_for_two_matching_fresh_frames_after_wrong_picture(self):
        (image, measured), trace = self.sample([b'cached', b'wrong', b'wrong', b'right', b'right'])
        self.assertEqual(image, b'right')
        self.assertEqual(measured['freshMatchingFrames'], 2)
        self.assertEqual([t['consecutive'] for t in trace], [0, 0, 1, 2])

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

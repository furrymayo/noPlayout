"""Receipt aggregation unit vectors; these are not real-CEF acceptance receipts."""
import importlib.util
import json
from pathlib import Path
import subprocess
import tempfile
import unittest

spec = importlib.util.spec_from_file_location('m5_run_receipt_test', Path(__file__).with_name('run.py'))
assert spec is not None and spec.loader is not None
run = importlib.util.module_from_spec(spec)
spec.loader.exec_module(run)
NAMES = ('cef_designed_protocol', 'designed_recovery')
HEAD = 'a' * 40

class RecoveryReceipts(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.profile = self.root / 'profile'
        self.profile.mkdir()
        self.collected = []
        self.called = []

    def receipt(self, name, **changes):
        body = dict(head=HEAD, cases=[dict(name='unit-vector-only', verdict='PASS', detail='unit vector')])
        body.update(changes)
        (self.profile / ('m5-recovery-' + name + '.json')).write_text(json.dumps(body))

    def call(self, argv):
        self.called.append(Path(argv[0]).name)
        self.receipt(Path(argv[0]).name)

    def execute(self, call=None):
        return run.collect_recovery(self.root, self.profile, HEAD, call or self.call, self.collected)

    def test_success_requires_exactly_both_nonempty_matching_receipts(self):
        self.execute()
        self.assertEqual(self.called, list(NAMES))
        self.assertEqual([r['target'] for r in self.collected], list(NAMES))
        self.assertTrue(all(not r['errors'] for r in self.collected))

    def test_first_nonzero_does_not_prevent_second_execution_or_collection(self):
        def call(argv):
            self.call(argv)
            if self.called[-1] == NAMES[0]:
                raise ValueError('first executable failed; retained original log')
        with self.assertRaisesRegex(ValueError, 'Recovery'):
            self.execute(call)
        self.assertEqual(self.called, list(NAMES))
        self.assertEqual(len(self.collected), 2)
        self.assertTrue(self.collected[0]['errors'])
        self.assertFalse(self.collected[1]['errors'])
        self.assertEqual(self.collected[1]['receipt']['head'], HEAD)

    def test_timeout_or_missing_first_executable_still_runs_second(self):
        for error in (OSError('missing test executable'), subprocess.TimeoutExpired(['unit-vector'], 1)):
            with self.subTest(error=type(error).__name__):
                self.called.clear(); self.collected.clear()
                def call(argv):
                    self.called.append(Path(argv[0]).name)
                    if self.called[-1] == NAMES[0]: raise error
                    self.receipt(NAMES[1])
                with self.assertRaises(ValueError): self.execute(call)
                self.assertEqual(self.called, list(NAMES))
                self.assertEqual(len(self.collected), 2)

    def test_missing_either_receipt_fails_even_when_the_other_exists(self):
        for missing in NAMES:
            with self.subTest(missing=missing):
                self.called.clear(); self.collected.clear()
                for p in self.profile.glob('*.json'): p.unlink()
                def call(argv):
                    self.called.append(Path(argv[0]).name)
                    if self.called[-1] != missing: self.receipt(self.called[-1])
                with self.assertRaises(ValueError): self.execute(call)
                self.assertEqual(self.called, list(NAMES))
                self.assertEqual(len(self.collected), 2)

    def test_stale_empty_failed_duplicate_or_malformed_cases_fail(self):
        vectors = [dict(head='b'*40), dict(cases=[]), dict(cases=[dict(name='x', verdict='FAIL', detail='unit failure')]),
                   dict(cases=[dict(name='x', verdict='PASS', detail='')]*2), dict(cases='not-a-list'),
                   dict(cases=[dict(verdict='PASS', detail='missing name')])]
        for vector in vectors:
            with self.subTest(vector=vector):
                self.called.clear(); self.collected.clear()
                def call(argv):
                    self.called.append(Path(argv[0]).name)
                    self.receipt(self.called[-1], **(vector if self.called[-1] == NAMES[0] else {}))
                with self.assertRaises(ValueError): self.execute(call)
                self.assertEqual(self.called, list(NAMES))
                self.assertEqual(len(self.collected), 2)
                self.assertFalse(self.collected[1]['errors'])

if __name__ == '__main__': unittest.main()

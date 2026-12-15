"""Missing, stale or declarative evidence must never qualify native/software rows."""
from pathlib import Path
import tempfile
import unittest
import evidence as m
class EvidenceTests(unittest.TestCase):
    def test_no_evidence_is_not_a_pass(self):
        with tempfile.TemporaryDirectory() as tmp:self.assertEqual(m.software_rows(Path(tmp),'a'*40),{})
    def test_empty_native_initialization_is_not_native_suite_qualification(self):
        for text in ('','test result: ok. 0 passed; 0 failed; 0 ignored;'):
            with self.assertRaises(ValueError):m.native_suites(text)
if __name__=='__main__':unittest.main()

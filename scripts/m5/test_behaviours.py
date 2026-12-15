"""Rejected behaviour inputs are generated copies, never edits to pinned fixtures."""
import hashlib
from pathlib import Path
import tempfile
import unittest
import run as m
class BehaviourInputs(unittest.TestCase):
    def test_generates_real_picker_inputs_without_mutating_bundled_font(self):
        root=Path(__file__).resolve().parents[2];font=root/'fixtures/designed/fonts/Barlow-SemiBold.ttf'
        before=hashlib.sha256(font.read_bytes()).hexdigest()
        with tempfile.TemporaryDirectory() as tmp:
            out=Path(tmp)
            m.behaviour_inputs(root,out)
            for name in ('reference.png','forbidden.ttf','invalid.zip','coded.zip'):self.assertTrue((out/name).is_file())
            self.assertNotEqual(hashlib.sha256((out/'forbidden.ttf').read_bytes()).hexdigest(),before)
        self.assertEqual(hashlib.sha256(font.read_bytes()).hexdigest(),before)
if __name__=='__main__':unittest.main()

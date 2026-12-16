"""Portable required-output CLI tests; generated inventory, never an ADR write."""
import io,json,tempfile,unittest
from contextlib import redirect_stderr,redirect_stdout
from pathlib import Path
from unittest.mock import patch
import adr_inventory as m

class AdrInventoryCliTests(unittest.TestCase):
    def test_missing_destination_is_argparse_refusal_before_inventory(self):
        with patch.object(m,'inventory') as inventory,redirect_stderr(io.StringIO()) as error:
            with self.assertRaises(SystemExit) as stopped:m.main([])
        self.assertEqual(stopped.exception.code,2);self.assertIn('output',error.getvalue())
        self.assertIn('required',error.getvalue());inventory.assert_not_called()

    def test_only_explicit_new_destination_is_written(self):
        generated=dict(next=2,refs={'refs/heads/unit':['docs/adr/0001-unit.md']},worktrees={})
        with tempfile.TemporaryDirectory() as tmp:
            directory=Path(tmp);destination=directory/'chosen.json'
            with patch.object(m,'inventory',return_value=generated) as inventory,redirect_stdout(io.StringIO()):
                self.assertEqual(m.main([str(destination)]),0)
            inventory.assert_called_once_with();self.assertEqual(json.loads(destination.read_text()),generated)
            self.assertEqual(set(directory.iterdir()),{destination});before=destination.read_bytes()
            with patch.object(m,'inventory') as inventory,redirect_stderr(io.StringIO()):
                with self.assertRaises(SystemExit) as stopped:m.main([str(destination)])
            self.assertEqual(stopped.exception.code,2);self.assertEqual(destination.read_bytes(),before)
            inventory.assert_not_called()

    def test_broken_output_symlink_is_never_followed(self):
        with tempfile.TemporaryDirectory() as tmp:
            directory=Path(tmp);destination=directory/'chosen.json';missing=directory/'missing'
            destination.symlink_to(missing)
            with patch.object(m,'inventory') as inventory,redirect_stderr(io.StringIO()):
                with self.assertRaises(SystemExit) as stopped:m.main([str(destination)])
            self.assertEqual(stopped.exception.code,2);self.assertTrue(destination.is_symlink())
            self.assertFalse(missing.exists());inventory.assert_not_called()

if __name__=='__main__':unittest.main()

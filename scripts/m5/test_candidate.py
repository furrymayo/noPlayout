"""Unqualified candidates are inventories, not hardware acceptance."""
import importlib.util
from pathlib import Path
import tempfile
import unittest
spec=importlib.util.spec_from_file_location('candidate_kit',Path(__file__).with_name('kit.py'))
assert spec and spec.loader
kit=importlib.util.module_from_spec(spec);spec.loader.exec_module(kit)
class CandidateTests(unittest.TestCase):
    def test_candidate_cannot_bypass_missing_products_or_create_partial_stage(self):
        with tempfile.TemporaryDirectory() as tmp:
            old=kit.ROOT;setattr(kit,'ROOT',Path(tmp)/'absent');stage=Path(tmp)/'stage'
            try:
                with self.assertRaises(ValueError):kit.package(stage,candidate=True)
                self.assertFalse(stage.exists())
            finally:setattr(kit,'ROOT',old)
    def test_unqualified_inspection_still_refuses_missing_files(self):
        with tempfile.TemporaryDirectory() as tmp:
            self.assertEqual(kit.inspect(Path(tmp),require_ready=False)['verdict'],'FAIL')
    def test_readiness_rows_name_pending_owners_and_do_not_infer_physical_pass(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp);report=kit.dry_run(root,root/'stage',lambda _:dict(verdict='PASS'))
            rows=report['readiness']
            self.assertEqual(rows['nativeTransfer']['status'],'PENDING')
            self.assertEqual(rows['nativeTransfer']['owner'],'Caleb')
            self.assertEqual(rows['previewCapture']['status'],'PENDING')
            self.assertEqual(rows['previewCapture']['owner'],'E')
            self.assertEqual(rows['receiverPreparation']['status'],'PENDING')
            self.assertEqual(rows['coLoadReceiver']['status'],'PENDING')
            self.assertIn('receipts required',rows['receiverPreparation']['reason'])
            self.assertEqual(rows['softwareIntegration']['status'],'FAIL')
            for row in rows.values():
                self.assertIn(row['status'],('PASS','FAIL','PENDING','STOP'))
                if row['status'] in ('PENDING','STOP'):self.assertTrue(row['owner'])
if __name__=='__main__':unittest.main()

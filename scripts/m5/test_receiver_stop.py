"""R r11 publication STOP is not a missing implementation or a receiver PASS."""
import shutil
import subprocess
import tempfile
from pathlib import Path
import unittest
from typing import Any
import evidence
import kit

class ReceiverStopTests(unittest.TestCase):
    def test_r15_merged_method_fix_is_not_still_reported_as_a_live_504_stop(self):
        self.assertIn('68d3e31',kit.RECEIVER_STOP)
        self.assertIn('fresh natural',kit.RECEIVER_STOP)
        self.assertNotIn('K r13 natural F4 real play returns 504',kit.RECEIVER_STOP)
    def test_r13_cut_capture_is_retained_as_out_of_domain_not_a_defect(self):
        self.assertIn('out-of-domain diagnostic',kit.RECEIVER_STOP)
        self.assertIn('natural',kit.RECEIVER_STOP)
        self.assertIn('preflight-03',kit.RECEIVER_STOP)
        self.assertNotIn('F4 lossless prerequisite FAIL',kit.RECEIVER_STOP)
    def test_r12_approved_interface_does_not_leave_a_publication_hold(self):
        self.assertIn('reviewed',kit.RECEIVER_STOP)
        self.assertIn('publication STOP lifted',kit.RECEIVER_STOP)
        self.assertNotIn('pending required Fable review',kit.RECEIVER_STOP)
    def test_editor_publication_stop_does_not_relabel_implemented_interface_or_physical_ownership(self):
        with tempfile.TemporaryDirectory() as tmp:
            # Real source inventory and Git identity, deliberately no builds or receipts.
            root=Path(tmp).resolve();stage=root/'no-candidate'
            sources=('scripts/m5/ndi_matrix.py','scripts/m5/native_matrix.py',
                     'scripts/m5/capture_series.py','scripts/m5/coload_receiver.py',
                     'scripts/m5/observer.py','scripts/m5/coload_runner.py',
                     'fixtures/designed/acceptance/scenarios.json')
            for name in sources:
                target=root/name;target.parent.mkdir(parents=True,exist_ok=True)
                shutil.copyfile(kit.ROOT/name,target)
                self.assertEqual(target.read_bytes(),(kit.ROOT/name).read_bytes())
            def git(*args):
                return subprocess.check_output(['git','-C',str(root),*args],text=True,stderr=subprocess.PIPE).strip()
            git('init','--initial-branch=unit/readiness-inventory')
            git('add','--','scripts','fixtures')
            git('-c','user.name=UNIT','-c','user.email=unit@example.invalid','-c','commit.gpgsign=false','commit','-m','UNIT isolated readiness inventory')
            head=git('rev-parse','HEAD');self.assertRegex(head,r'^[0-9a-f]{40}$')
            self.assertNotEqual(root,kit.ROOT)
            self.assertFalse((root/'target/m5-evidence'/head).exists())
            self.assertEqual(evidence.software_rows(root,head),{})
            result:Any=kit.dry_run(root,stage,lambda _:dict(verdict='PASS'))
            self.assertEqual(evidence.software_rows(root,head),{})
            self.assertFalse((root/'target/m5-evidence'/head).exists());self.assertFalse(stage.exists())
            self.assertEqual(git('status','--porcelain'),'')
            self.assertEqual(result['readiness']['softwareIntegration']['status'],'FAIL')
            for name in evidence.REQUIRED_SOFTWARE_ROWS:
                self.assertIn(name,result['readiness']['softwareIntegration']['reason'])
            for name in ('receiverPreparation','coLoadReceiver'):
                self.assertEqual(result['readiness'][name]['owner'],'K')
            for name in ('nativeTransfer','ndiF1F7','recoveryOnM2','cadenceDiagnosticOnM2','coLoadOnM2','nativeAuthoringAndBehaviours'):
                self.assertEqual(result['readiness'][name]['status'],'PENDING')
                self.assertEqual(result['readiness'][name]['owner'],'Caleb')
            self.assertEqual(result['readiness']['reviewAndStaging']['status'],'STOP')
            self.assertEqual(result['readiness']['reviewAndStaging']['owner'],'franky')
            self.assertEqual(result['verdict'],'FAIL')
        for name in ('receiverPreparation','coLoadReceiver'):
            self.assertEqual(result['readiness'][name]['status'],'PENDING')
            self.assertIn('exact-head built/packaged hashes',result['readiness'][name]['reason'])
            self.assertIn('source inventory is not proof',result['readiness'][name]['reason'])
            self.assertNotIn('publication STOP pending',result['readiness'][name]['reason'])
            self.assertIn('receipts required',result['readiness'][name]['reason'])
            self.assertNotIn('unavailable',result['readiness'][name]['reason'])
        self.assertEqual(result['readiness']['ndiF1F7']['status'],'PENDING')
        self.assertEqual(result['readiness']['ndiF1F7']['owner'],'Caleb')
        self.assertIn(result['verdict'],('STOP','FAIL'))

if __name__=='__main__':unittest.main()

"""R r11 publication STOP is not a missing implementation or a receiver PASS."""
import tempfile
from pathlib import Path
import unittest
from typing import Any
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
            result:Any=kit.dry_run(kit.ROOT,Path(tmp)/'no-candidate',lambda _:dict(verdict='PASS'))
        for name in ('receiverPreparation','coLoadReceiver'):
            self.assertEqual(result['readiness'][name]['status'],'STOP')
            self.assertIn('editor',result['readiness'][name]['reason'])
            self.assertIn('R r11',result['readiness'][name]['reason'])
            self.assertIn('report-fb3b76a.txt',result['readiness'][name]['reason'])
            self.assertIn('publication STOP',result['readiness'][name]['reason'])
            self.assertIn('implemented',result['readiness'][name]['reason'])
            self.assertNotIn('unavailable',result['readiness'][name]['reason'])
        self.assertEqual(result['readiness']['ndiF1F7']['status'],'PENDING')
        self.assertEqual(result['readiness']['ndiF1F7']['owner'],'Caleb')
        self.assertIn(result['verdict'],('STOP','FAIL'))

if __name__=='__main__':unittest.main()

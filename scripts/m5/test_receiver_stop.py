"""Known R9 seam incompatibility is STOP, never a receiver PASS inferred from inventory."""
import tempfile
from pathlib import Path
import unittest
from typing import Any
import kit

class ReceiverStopTests(unittest.TestCase):
    def test_private_editor_identity_gap_blocks_software_not_physical_ownership(self):
        with tempfile.TemporaryDirectory() as tmp:
            result:Any=kit.dry_run(kit.ROOT,Path(tmp)/'no-candidate',lambda _:dict(verdict='PASS'))
        for name in ('receiverPreparation','coLoadReceiver'):
            self.assertEqual(result['readiness'][name]['status'],'STOP')
            self.assertIn('editor',result['readiness'][name]['reason'])
            self.assertIn('m5.rs:195',result['readiness'][name]['reason'])
        self.assertEqual(result['readiness']['ndiF1F7']['status'],'PENDING')
        self.assertEqual(result['readiness']['ndiF1F7']['owner'],'Caleb')
        self.assertIn(result['verdict'],('STOP','FAIL'))

if __name__=='__main__':unittest.main()

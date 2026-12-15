"""Receipt controls are unit vectors, not native/NDI proof."""
import hashlib
import importlib
import unittest

class CaptureReceiptTests(unittest.TestCase):
    def adapter(self):return importlib.import_module('receiver_adapter')
    def test_exact_capture_action_is_required_never_status_or_program_substituted(self):
        m=self.adapter();png=b'\x89PNG\r\n\x1a\nunit-vector'
        receipt=dict(m5IdentityAction=37,hash=hashlib.sha256(png).hexdigest())
        self.assertEqual(m.capture_action(receipt,png),37)
        for value in (None,True,-1,2**32,1.0,'37'):
            with self.subTest(value=value),self.assertRaisesRegex(ValueError,'capture.*action'):
                m.capture_action(dict(receipt,m5IdentityAction=value),png)
        with self.assertRaisesRegex(ValueError,'capture.*action'):m.capture_action(dict(hash=receipt['hash'],commandSeq=37),png)
    def test_capture_artifact_hash_must_match_the_same_receipt(self):
        m=self.adapter()
        with self.assertRaisesRegex(ValueError,'capture.*hash'):m.capture_action(dict(m5IdentityAction=3,hash='0'*64),b'\x89PNG\r\n\x1a\nwrong')

if __name__=='__main__':unittest.main()

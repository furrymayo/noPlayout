"""Receipt controls are unit vectors, not native/NDI proof."""
import hashlib
import importlib
import unittest

class CaptureReceiptTests(unittest.TestCase):
    def adapter(self):return importlib.import_module('receiver_adapter')
    def test_positive_receiver_refuses_missing_or_explicit_cut_entry_receipts(self):
        m=self.adapter()
        for receipt in (None,{},dict(entryMode='explicitCut'),dict(entryMode=None),dict(entryMode='natural'),dict(entryMode='natural',response={'result':{'statusCode':504}})):
            with self.subTest(receipt=receipt),self.assertRaisesRegex(ValueError,'natural'):
                m.positive_entry(receipt)
        good=dict(entryMode='natural',request=dict(op='command',command=dict(cmd='play',skipAnimation=False)),response=dict(dispatched=dict(seq=7),result=dict(seq=7,statusCode=200)))
        self.assertEqual(m.positive_entry(good), 'natural')
    def test_fixed_first_frame_window_keeps_rational_boundary_and_segment(self):
        m=self.adapter();patch=dict(fixture=4,revision=1,segment=1,timeUs=9983317)
        self.assertTrue(m.sample_eligible(patch,4,1,1,10000000,65000000,60000,1001))
        self.assertFalse(m.sample_eligible(dict(patch,timeUs=9983316),4,1,1,10000000,65000000,60000,1001))
        self.assertFalse(m.sample_eligible(dict(patch,segment=2),4,1,1,10000000,65000000,60000,1001))
        with self.assertRaises(ValueError):m.sample_eligible(patch,4,1,1,65000001,65000000,60000,1001)
    def test_exact_capture_action_is_required_never_status_or_program_substituted(self):
        m=self.adapter();png=b'\x89PNG\r\n\x1a\nunit-vector'
        receipt=dict(m5IdentityAction=37,hash=hashlib.sha256(png).hexdigest())
        self.assertEqual(m.capture_action(receipt,png),37)
        for value in (None,True,-1,2**32,1.0,'37'):
            with self.subTest(value=value),self.assertRaisesRegex(ValueError,'capture.*action'):
                m.capture_action(dict(receipt,m5IdentityAction=value),png)
        with self.assertRaisesRegex(ValueError,'capture.*action'):m.capture_action(dict(hash=receipt['hash'],commandSeq=37),png)
    def test_each_native_attempt_gets_a_fresh_owned_profile_path(self):
        m=self.adapter()
        first=m.profile_path('F1');second=m.profile_path('F1')
        self.assertNotEqual(first,second)
        self.assertFalse(first.exists());self.assertFalse(second.exists())
    def test_declared_millisecond_target_serializes_as_integer_microseconds(self):
        m=self.adapter()
        self.assertEqual(m.target_us(1000.0),1000000)
        self.assertEqual(type(m.target_us(1000.0)),int)
        self.assertEqual(m.target_us(.0005),1)
        for value in (-1,True,float('nan'),float('inf')):
            with self.subTest(value=value),self.assertRaises(ValueError):m.target_us(value)
    def test_capture_artifact_hash_must_match_the_same_receipt(self):
        m=self.adapter()
        with self.assertRaisesRegex(ValueError,'capture.*hash'):m.capture_action(dict(m5IdentityAction=3,hash='0'*64),b'\x89PNG\r\n\x1a\nwrong')

if __name__=='__main__':unittest.main()

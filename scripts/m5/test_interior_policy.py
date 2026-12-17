"""R18 acquisition coverage controls; synthetic unit values, no pixel/NDI evidence."""
import importlib
import unittest

class InteriorPolicyTests(unittest.TestCase):
    def module(self):return importlib.import_module('receiver_adapter')
    def eligible(self,time,target=10000000,duration=65000000,next_target=None,num=60000,den=1001):
        return self.module().acquisition_eligible(dict(fixture=6,revision=1,action=2,segment=1,timeUs=time),6,1,1,target,duration,num,den,action=2,next_target=next_target)
    def test_inclusive_upper_and_original_rational_lower(self):
        self.assertTrue(self.eligible(10250000,next_target=65000000))
        self.assertFalse(self.eligible(10250001,next_target=65000000))
        self.assertTrue(self.eligible(9983317))
        self.assertFalse(self.eligible(9983316))
    def test_next_lower_edge_is_strict_not_rounded(self):
        self.assertTrue(self.eligible(748999,target=500000,duration=1000000,next_target=750000,num=1000,den=1))
        self.assertFalse(self.eligible(749000,target=500000,duration=1000000,next_target=750000,num=1000,den=1))
        self.assertFalse(self.eligible(749001,target=500000,duration=1000000,next_target=750000,num=1000,den=1))
        self.assertTrue(self.eligible(733316,target=500000,duration=1000000,next_target=750000))
        self.assertFalse(self.eligible(733317,target=500000,duration=1000000,next_target=750000))
    def test_end_target_and_entry_keep_r17_rules(self):
        self.assertTrue(self.eligible(983317,target=1000000,duration=1000000))
        self.assertFalse(self.eligible(983316,target=1000000,duration=1000000))
        self.assertFalse(self.eligible(1000001,target=1000000,duration=1000000))
        self.assertTrue(self.eligible(250000,target=0,duration=1000000,next_target=250000))
        self.assertFalse(self.eligible(250001,target=0,duration=1000000,next_target=250000))
    def test_duplicate_or_backward_next_target_is_refused(self):
        for value in (500000,499999,1000001):
            with self.subTest(nextTarget=value),self.assertRaises(ValueError):
                self.eligible(500000,target=500000,duration=1000000,next_target=value)
    def test_actual_identity_time_is_used_for_every_comparison(self):
        m=self.module();sample=dict(targetUs=750000,decoded=dict(timeUs=782690))
        self.assertEqual(m.comparison_identity_us(sample),782690)
        self.assertEqual(sample['targetUs'],750000)
    def test_no_one_frame_satisfies_two_interior_targets(self):
        for time in (733316,733317,749999,750000,766683,782690):
            with self.subTest(timeUs=time):
                self.assertFalse(self.eligible(time,target=500000,duration=1000000,next_target=750000) and self.eligible(time,target=750000,duration=1000000,next_target=1000000))

if __name__=='__main__':unittest.main()

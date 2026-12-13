"""D5's authorized sustained-RSS definition; synthetic observations only."""
import unittest
import test_coload as base
m=base.m
sample=base.CoLoadTests().sample

class D5Tests(unittest.TestCase):
    def rows(self, values):
        return [sample(phase='baseline')]+[sample(combinedMiB=v) for v in values]+[sample(phase='after',editorState='stopped')]
    def test_nine_is_visible_but_ten_consecutive_samples_fail(self):
        for count in (1,2,9,10,11):
            result=m.judge(self.rows([6145]*count))
            self.assertEqual(result['verdict'],'FAIL' if count>=10 else 'PASS')
            self.assertEqual(result['sampledPeakRSSMiB'],6145)
            self.assertEqual(result['secondsOverCombinedRSSLimit'],count)
    def test_at_line_resets_streak_but_not_total_seconds(self):
        result=m.judge(self.rows([6145]*9+[6144]+[7000]*9))
        self.assertEqual(result['verdict'],'PASS')
        self.assertEqual(result['sampledPeakRSSMiB'],7000)
        self.assertEqual(result['secondsOverCombinedRSSLimit'],18)
    def test_statistics_present_for_pass_fail_and_missing_measurements(self):
        for values in ([],[1000],[7000]*10):
            result=m.judge(self.rows(values))
            self.assertIn('sampledPeakRSSMiB',result)
            self.assertIn('secondsOverCombinedRSSLimit',result)
            self.assertIn('peak',m.summary_line(result).lower())
            self.assertIn('seconds',m.summary_line(result).lower())
        self.assertIsNone(m.judge([])['sampledPeakRSSMiB'])

if __name__=='__main__':unittest.main()

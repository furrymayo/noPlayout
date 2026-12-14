"""Synthetic co-load controls, never an M2/NDI pass."""
import importlib.util
from pathlib import Path
import unittest

spec=importlib.util.spec_from_file_location('m5_coload',Path(__file__).with_name('co-load.py'))
assert spec and spec.loader
m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)

class CoLoadTests(unittest.TestCase):
    def sample(self, **changes):
        value=dict(phase='edit',editorMiB=100,combinedMiB=2000,swapBytes=0,pressure=1,
                   editorState='running',k2=0,recoveries=0,childRestarts=0,oraclePassed=True,
                   nocomms=True,identity='test-head',channels=2,width=1920,height=1080,
                   rateNum=60000,rateDen=1001,previews=False,programRenderers=4,
                   priorityPassed=True)
        value.update(changes);return value
    def test_clean_and_missing_evidence(self):
        self.assertEqual(m.judge([self.sample(phase='baseline'),self.sample(),self.sample(phase='after',editorState='stopped')])['verdict'],'PASS')
        self.assertEqual(m.judge([])['verdict'],'FAIL')
        self.assertEqual(m.judge([self.sample()])['verdict'],'FAIL')
    def test_two_editor_samples_and_any_swap_warning_or_recovery_fail(self):
        clean=[self.sample(phase='baseline'),self.sample(),self.sample(phase='after',editorState='stopped')]
        for fields in [dict(swapBytes=1),dict(pressure=2),dict(k2=1),dict(recoveries=1),dict(childRestarts=1),dict(oraclePassed=False),dict(nocomms=False),dict(editorState='failed'),dict(priorityPassed=False),dict(channels=1),dict(programRenderers=3)]:
            rows=[dict(x) for x in clean];rows[1].update(fields)
            self.assertEqual(m.judge(rows)['verdict'],'FAIL',fields)
        self.assertEqual(m.judge([clean[0],self.sample(editorMiB=769),self.sample(editorMiB=769),clean[2]])['verdict'],'FAIL')
    def test_combined_budget_is_not_relaxed(self):
        # D5 replaces the provisional two-sample interpretation with ten samples.
        rows=[self.sample(phase='baseline')]+[self.sample(combinedMiB=6145) for _ in range(10)]+[self.sample(phase='after',editorState='stopped')]
        self.assertEqual(m.judge(rows)['verdict'],'FAIL')
    def test_process_birth_identity_rejects_pid_reuse(self):
        p=m.parse_ps('10 1 1024 0 Mon Dec 13 12:00:00 2026\n11 10 512 10 Mon Dec 13 12:00:01 2026')
        tracker=m.Tree(10,p)
        self.assertEqual(tracker.rss(p),1536)
        p[11]['birth']='Tue Dec 14 12:00:01 2026';p[11]['ppid']=1
        self.assertEqual(tracker.rss(p),1024)
        p[10]['birth']='Tue Dec 14 12:00:00 2026'
        with self.assertRaises(ValueError):tracker.rss(p)
    def test_units_and_pressure_are_not_guessed(self):
        self.assertEqual(m.swap_bytes('total = 1024.00M used = 0.50M free = 1023.50M'),524288)
        self.assertEqual(m.compressed_bytes('Mach Virtual Memory Statistics: (page size of 16384 bytes)\nPages occupied by compressor: 2.'),32768)
        with self.assertRaises(ValueError):m.swap_bytes('unsupported')
    def test_counter_reset_and_head_change_cannot_hide_recovery(self):
        rows=[self.sample(phase='baseline',k2=2),self.sample(k2=0),self.sample(phase='after',editorState='stopped')]
        self.assertEqual(m.judge(rows)['verdict'],'FAIL')
        rows[1]=self.sample(identity='other-head')
        self.assertEqual(m.judge(rows)['verdict'],'FAIL')

if __name__=='__main__':unittest.main()

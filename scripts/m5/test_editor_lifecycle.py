"""R9 teardown ruling controls. No real app/NDI acceptance implied."""
import json
from pathlib import Path

import unittest
from test_observer import fixture

class EditorLifecycleTests(unittest.TestCase):
    def log(self,f,kind,event='start',seq=1):
        path=f.out/'runner-steps.jsonl'
        row=dict(format='m5-coload-step/1',runId='test-window',seq=seq,kind=kind,event=event,startedMono=f.clock())
        with path.open('a') as log:log.write(json.dumps(row)+'\n')
        return seq
    def running(self,f):
        f.health['editor']=dict(state='running',pid=400)
        f.probe.rows[400]=dict(ppid=100,birth='editor',exe=str(f.root/'bin/noplayout-renderer'))
    def stop(self,f,state='idle'):
        f.health['editor']=dict(state=state);f.probe.rows.pop(400,None)
    def test_normal_enter_and_leave_are_information_not_replacements(self):
        with fixture() as f:
            sampler=f.sampler();sampler.sample('baseline');f.clock.step()
            enter=self.log(f,'enter Edit');self.running(f)
            self.assertEqual(sampler.sample('baseline',step=enter)['childRestarts'],0)
            f.clock.step();leave=self.log(f,'leave Edit',seq=2);sampler.sample('baseline',step=leave)
            f.clock.step();self.stop(f)
            row=sampler.sample('baseline',step=leave);self.assertEqual(row['childRestarts'],0)
            info=[json.loads(x) for x in (f.out/'helper-churn.jsonl').read_text().splitlines()][-1]
            self.assertEqual(info['editorStarts'],1);self.assertEqual(info['editorTeardowns'],1)
            self.assertNotIn('editorStarts',row);self.assertNotIn('editorTeardowns',row)
    def test_null_without_step_is_replacement(self):
        with fixture() as f:
            self.running(f);sampler=f.sampler();sampler.sample('baseline');f.clock.step();self.stop(f)
            self.assertEqual(sampler.sample('baseline')['childRestarts'],1)
    def test_failed_null_is_replacement_even_inside_leave_window(self):
        with fixture() as f:
            self.running(f);sampler=f.sampler();sampler.sample('baseline');f.clock.step()
            leave=self.log(f,'leave Edit');self.stop(f,'failed')
            self.assertEqual(sampler.sample('baseline',step=leave)['childRestarts'],1)
    def test_pid_swap_inside_leave_window_is_still_replacement(self):
        with fixture() as f:
            self.running(f);sampler=f.sampler();sampler.sample('baseline');f.clock.step()
            leave=self.log(f,'leave Edit');f.health['editor']['pid']=401;f.probe.rows[401]=f.probe.rows.pop(400)
            self.assertEqual(sampler.sample('baseline',step=leave)['childRestarts'],1)
    def test_null_to_pid_outside_enter_step_is_replacement(self):
        with fixture() as f:
            sampler=f.sampler();sampler.sample('baseline');f.clock.step();self.running(f)
            self.assertEqual(sampler.sample('baseline')['childRestarts'],1)
    def test_teardown_not_completed_within_five_seconds_fails_named(self):
        with fixture() as f:
            self.running(f);sampler=f.sampler();sampler.sample('baseline');f.clock.step();leave=self.log(f,'leave Edit')
            for _ in range(5):sampler.sample('baseline',step=leave);f.clock.step()
            with self.assertRaisesRegex(ValueError,'editor-teardown-incomplete'):sampler.sample('baseline',step=leave)
    def test_step_claim_requires_the_logged_run_and_latest_sequence(self):
        with fixture() as f:
            sampler=f.sampler();sampler.sample('baseline');f.clock.step();self.running(f)
            with self.assertRaisesRegex(ValueError,'step'):sampler.sample('baseline',step=1)
    def test_null_at_five_seconds_is_allowed_but_not_after_five(self):
        for final,expected in [(5,0),(5.01,None)]:
            with self.subTest(final=final),fixture() as f:
                self.running(f);sampler=f.sampler();sampler.sample('baseline');f.clock.step();leave=self.log(f,'leave Edit')
                for _ in range(5):sampler.sample('baseline',step=leave);f.clock.step()
                if final>5:f.clock.now+=.01
                self.stop(f)
                if expected is None:
                    with self.assertRaisesRegex(ValueError,'editor-teardown-incomplete'):sampler.sample('baseline',step=leave)
                else:self.assertEqual(sampler.sample('baseline',step=leave)['childRestarts'],expected)

if __name__=='__main__':unittest.main()

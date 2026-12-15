"""Observer/driver integration against explicitly fake sources, never an M2 pass."""
import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import unittest
from test_observer import fixture, HERE, TOKEN

def module(name):
    spec=importlib.util.spec_from_file_location('m5_'+name,HERE/(name+'.py'));assert spec and spec.loader
    m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m);return m

class IntegrationTests(unittest.TestCase):
    def test_physical_coload_prompts_are_not_hidden_in_a_redirected_log(self):
        import io
        run=module('run');log=io.StringIO()
        self.assertEqual(run.subprocess_stdio('coload',log),dict(stdout=None,stderr=None))
        self.assertIs(run.subprocess_stdio('author',log)['stdout'],log)
    def test_observer_packaged_without_operator_path_prompt(self):
        kit=module('kit')
        self.assertIn('scripts/m5/observer.py',kit.REQUIRED)
        self.assertIn('scripts/m5/coload_runner.py',kit.REQUIRED)
        text=(HERE/'run.py').read_text();self.assertNotIn("input('Observer executable: ')",text)
    def test_nocomms_unique_confirmed_or_manual_only_when_not_unique(self):
        runner=module('coload_runner');calls=[]
        rows={12:dict(exe='/test/nocommsd')}
        self.assertEqual(runner.nocomms_pid(rows,lambda text:calls.append(text) or 'y'),12)
        self.assertEqual(len(calls),1);self.assertIn('detected',calls[0])
        with self.assertRaises(ValueError):runner.nocomms_pid(rows,lambda _: 'n')
        rows[13]=dict(exe='/test/nocommsd');self.assertEqual(runner.nocomms_pid(rows,lambda _: '13'),13)
        with self.assertRaises(ValueError):runner.nocomms_pid(rows,lambda _: '99')
    def test_coload_dry_run_actually_invokes_persistent_observer_against_fake_api(self):
        with fixture() as f:
            # This test-only entry injects the explicitly fake process fixture; the
            # installed observer CLI has NO fake-process flag or bypass.
            driver=f.out/'fake-test-driver.py'
            driver.write_text('import sys,json\nfrom pathlib import Path\nsys.path.insert(0,'+repr(str(HERE))+')\nfrom test_observer import Probe,load\nroot=Path('+repr(str(f.root))+')\ns=load().Sampler(root,root/"work/profiles/live",root/"results/test-window","test-window",probe=Probe(root))\nfor line in sys.stdin:\n print(json.dumps(s.sample(json.loads(line)["phase"])),flush=True)\n')
            output=f.root/'results/dry-output'
            result=subprocess.run([sys.executable,str(HERE/'co-load.py'),'--dry-run','--output',str(output),'--observer',sys.executable,str(driver)],capture_output=True,text=True,timeout=10)
            self.assertEqual(result.returncode,0,result.stderr)
            self.assertNotIn(TOKEN,result.stdout+result.stderr)
            doc=json.loads((output/'result.json').read_text())
            self.assertEqual(doc['verdict'],'NOT_YET_EXERCISED')
            self.assertEqual(len(doc['observerSamples']),2)
            self.assertEqual(doc['observerSamples'][1]['childRestarts'],0)
            self.assertNotIn(TOKEN,json.dumps(doc))
    def test_packaged_observer_arguments_reach_child_and_errors_are_retained(self):
        with fixture() as f:
            f.status=500;output=f.root/'results/failing-dry-run'
            config=f.out/'observer.json';config.write_text(json.dumps(dict(kit=str(f.root),profile=str(f.profile),output=str(f.out),runId='test-window')))
            result=subprocess.run([sys.executable,str(HERE/'co-load.py'),'--dry-run','--output',str(output),'--observer',sys.executable,str(HERE/'observer.py'),'--config',str(config),'--stream'],capture_output=True,text=True,timeout=10)
            self.assertNotEqual(result.returncode,0)
            self.assertTrue((output/'observer-errors.log').is_file(),result.stderr)
            errors=(output/'observer-errors.log').read_text();self.assertIn('health status failure',errors)
            self.assertNotIn(TOKEN,result.stdout+result.stderr+errors)
    def test_nonzero_initial_restart_is_not_accepted(self):
        co=module('co-load')
        from test_coload import CoLoadTests
        factory=CoLoadTests().sample
        samples=[factory(phase='baseline',childRestarts=1),factory(childRestarts=1),factory(phase='after',childRestarts=1,editorState='stopped')]
        self.assertEqual(co.judge(samples)['verdict'],'FAIL')

if __name__=='__main__':unittest.main()

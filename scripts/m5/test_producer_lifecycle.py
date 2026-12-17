"""UNIT lifecycle/hash/handshake controls; fake reports never qualify co-load."""
import hashlib,importlib.util,io,json,shutil,subprocess,sys,tempfile,time,unittest
from pathlib import Path
from types import SimpleNamespace
from typing import Any
from unittest.mock import patch
from test_observer import fixture,HERE
import evidence
import coload_receiver as receiver
import kit


def driver():
    spec=importlib.util.spec_from_file_location('producer_coload_driver',HERE/'co-load.py')
    assert spec is not None and spec.loader is not None
    module=importlib.util.module_from_spec(spec);spec.loader.exec_module(module);return module

class ProducerLifecycle(unittest.TestCase):
    def test_one_session_across_phases_carries_reports_and_failed_child_never_restarts(self):
        with fixture() as f:
            for index,channel in enumerate(f.health['channels']):
                channel['ndi']=dict(enabled=True,layout='fill_alpha',fill_type='unshaped',senders=[dict(kind='fill_alpha',name='NOPLAYOUT M5 unit'+str(index))])
            (f.out/'receiver').mkdir(exist_ok=True)
            executable=f.root/'bin/tests/m5_coload_transport';executable.parent.mkdir();executable.write_bytes(b'UNIT helper only')
            inventory=json.loads((f.root/'inventory.json').read_text());inventory['bin/tests/m5_coload_transport']=hashlib.sha256(executable.read_bytes()).hexdigest();(f.root/'inventory.json').write_text(json.dumps(inventory))
            state:dict[str,Any]=dict(code=None,spawns=0)
            actual_atomic=receiver.atomic_json
            class Child:
                returncode=None
                def poll(self):return state['code']
                def wait(self,timeout):
                    self.returncode=0
                    result=f.out/'receiver/session/snapshot.json'
                    if result.is_file():actual_atomic(result.parent/'final.json',json.loads(result.read_text()))
                    return 0
            def spawn(*args,**kwargs):
                state['spawns']+=1;actual_atomic(f.out/'receiver/session/ready.json',{'status':'PASS'});return Child()
            def publish(path,value):
                actual_atomic(path,value)
                if path.name=='request.json' and state['spawns']:
                    rows=[dict(source='NOPLAYOUT M5 unit'+str(i),rateNum=60000,rateDen=1001,report={'pass':True,'frames':600,'failures':[],'receiver':{'UNIT':True}}) for i in (0,1)]
                    actual_atomic(path.parent/'snapshot.json',dict(runId='test-window',phase=value['phase'],requestSeq=value['seq'],writtenUnixMs=int(time.time()*1000),sources=rows))
            with patch.object(receiver.subprocess,'Popen',side_effect=spawn),patch.object(receiver,'atomic_json',side_effect=publish):
                p=receiver.Producer(f.sampler())
                for phase in ('baseline','edit','after'):
                    p.snapshot(phase);actual=json.loads((f.out/'receiver'/(phase+'.json')).read_text());self.assertEqual(actual['phase'],phase);self.assertIn('receiver',actual['sources'][0]['report'])
                self.assertEqual(state['spawns'],1);self.assertEqual(p.seq,3)
                state['code']=1
                with self.assertRaisesRegex(ValueError,'no restart'):p.snapshot('after')
                state['code']=None
                with self.assertRaises(ValueError):p.snapshot('after')
                self.assertEqual(state['spawns'],1);p.close()
    def test_inventory_requires_every_new_helper_and_rejects_tamper_and_unready_launch(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp).resolve()
            for name in kit.REQUIRED:
                path=root/name;path.parent.mkdir(parents=True,exist_ok=True);path.write_bytes(b'UNIT inventory placeholder, NOT a kit')
            (root/'VERSION').write_text('a'*40);(root/'fixtures/designed/acceptance/scenarios.json').write_text('{"ready":false}')
            kit.write_inventory(root)
            self.assertEqual(kit.inspect(root,require_ready=False)['verdict'],'PASS')
            self.assertEqual(kit.inspect(root,require_ready=True)['verdict'],'FAIL')
            for name in ('bin/tests/m5_coload_transport','scripts/m5/ndi_matrix.py','scripts/m5/native_matrix.py','scripts/m5/capture_series.py','scripts/m5/coload_receiver.py'):
                self.assertIn(name,kit.REQUIRED);path=root/name;original=path.read_bytes();path.write_bytes(b'tampered UNIT')
                self.assertEqual(kit.inspect(root,require_ready=False)['verdict'],'FAIL');path.write_bytes(original)
                path.unlink();self.assertIn(name,kit.inspect(root,require_ready=False)['missing']);path.write_bytes(original)
    def test_implemented_producer_inventory_never_implies_software_or_physical_pass(self):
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
            for name in ('nativeTransfer','ndiF1F7','recoveryOnM2','cadenceDiagnosticOnM2','coLoadOnM2','nativeAuthoringAndBehaviours'):
                self.assertEqual(result['readiness'][name]['status'],'PENDING')
                self.assertEqual(result['readiness'][name]['owner'],'Caleb')
            self.assertEqual(result['readiness']['reviewAndStaging']['status'],'STOP')
            self.assertEqual(result['readiness']['reviewAndStaging']['owner'],'franky')
            self.assertEqual(result['verdict'],'FAIL')
        for name in ('receiverPreparation','coLoadReceiver'):
            self.assertEqual(result['readiness'][name]['status'],'PENDING')
            self.assertEqual(result['readiness'][name]['owner'],'K')
            self.assertIn('lossless controls',result['readiness'][name]['reason'])
        self.assertEqual(result['readiness']['coLoadOnM2']['status'],'PENDING')
        self.assertEqual(result['readiness']['coLoadOnM2']['owner'],'Caleb')
        self.assertIn(result['verdict'],('STOP','FAIL')) # Existing qualification/launch guard is NOT lifted.
    def test_clean_process_exit_cannot_hide_missing_stale_or_failed_final_cumulative_report(self):
        for fault in ('missing','stale','failed','healthy'):
            with self.subTest(fault=fault),tempfile.TemporaryDirectory() as tmp:
                root=Path(tmp);p:Any=receiver.Producer.__new__(receiver.Producer)
                p.sampler=SimpleNamespace(run_id='UNIT-final');p.phase='after';p.names={'NOPLAYOUT M5 unit'}
                p.directory=root;p.stop=root/'stop';p.failed=False;p.log=None
                p.child=SimpleNamespace(returncode=0,wait=lambda timeout:0)
                report={'pass':fault!='failed','frames':600,'failures':[],'receiver':{'UNIT':True}}
                value=dict(runId='UNIT-final',phase='after',writtenUnixMs=int(time.time()*1000)-(3000 if fault=='stale' else 0),sources=[dict(source='NOPLAYOUT M5 unit',rateNum=60000,rateDen=1001,report=report)])
                if fault!='missing':(root/'final.json').write_text(json.dumps(value))
                if fault=='healthy':p.close()
                else:
                    with self.assertRaises(ValueError):p.close()
    def test_startup_handshake_precedes_first_sample_without_changing_observation_keys(self):
        co=driver()
        with fixture() as f:
            observation=f.sampler().sample('baseline')
            child=f.out/'UNIT-ready.py'
            child.write_text('import sys,json\nprint("M5_RECEIVER_READY",flush=True)\nfor line in sys.stdin:\n print('+repr(json.dumps(observation))+',flush=True)\n')
            first=f.out/'new';first.mkdir();stream=co.ObserverStream([sys.executable,str(child),'--producer-ready'],first)
            try:self.assertEqual(stream.sample('baseline'),observation)
            finally:self.assertEqual(stream.close(),0)
            bad=f.out/'UNIT-invalid-ready.py';bad.write_text('print("INVALID_READY",flush=True)\n')
            second=f.out/'invalid';second.mkdir()
            with self.assertRaisesRegex(ValueError,'startup response mismatch'):
                co.ObserverStream([sys.executable,str(bad),'--producer-ready'],second)

if __name__=='__main__':unittest.main()

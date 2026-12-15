"""Synthetic loopback API/process/receiver fixtures; never physical co-load evidence."""
import copy
from contextlib import contextmanager
from email.utils import formatdate
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from typing import Any

HERE=Path(__file__).resolve().parent
TOKEN='SECRET_zq-redact-me-1'
HEAD='a'*40

def load():
    spec=importlib.util.spec_from_file_location('m5_observer_tested',HERE/'observer.py')
    assert spec and spec.loader
    module=importlib.util.module_from_spec(spec);spec.loader.exec_module(module)
    return module

class Clock:
    def __init__(self):self.now=1.0
    def __call__(self):return self.now
    def step(self,seconds=1):self.now+=seconds

class Probe:
    def __init__(self,root):
        self.root=root
        self.rows:dict[int,dict[str,Any]]={100:dict(ppid=1,birth='engine-birth',exe=str(root/'bin/noplayout-engine'))}
        for pid in (200,201,202,300,301,302):
            self.rows[pid]=dict(ppid=100,birth='child-'+str(pid),exe=str(root/'bin'/('noplayout-output' if pid in (202,302) else 'noplayout-renderer')))
    def snapshot(self):return copy.deepcopy(self.rows)
    def executable(self,pid):return Path(self.rows[pid]['exe'])

class Fixture:
    def __init__(self,root):
        self.root=root;self.profile=root/'work/profiles/live';self.profile.mkdir(parents=True)
        self.out=root/'results/test-window';self.out.mkdir(parents=True)
        (root/'bin').mkdir();engine=root/'bin/noplayout-engine';engine.write_bytes(b'FAKE test engine bytes, not an executable')
        (root/'VERSION').write_text(HEAD)
        (root/'inventory.json').write_text(json.dumps({'bin/noplayout-engine':hashlib.sha256(engine.read_bytes()).hexdigest()}))
        (self.profile/'engine.token').write_text(TOKEN)
        self.clock=Clock();self.probe=Probe(root);self.status=200;self.delay=0;self.date_offset=0;self.oversize=False;self.invalid=False
        self.health:dict[str,Any]=dict(epoch='test-epoch',engine=dict(pid=100,uptime_ms=1000,previewMonitorsEffective=False),editor=dict(state='idle'),channels=[])
        for id,pid in [('1',200),('2',300)]:
            self.health['channels'].append(dict(id=id,format=dict(width=1920,height=1080,rate_num=60000,rate_den=1001),
                renderer=dict(pid=pid),standby=dict(pid=pid+1),
                supervisor=dict(activePid=pid,activeInc=1,standbyPid=pid+1,standbyInc=2,outputGeneration=0,promotions=0,coldRestores=0,records=[]),
                recovery=dict(standby=dict(launchFailures=0)),ndi=dict(senders=[dict(name='test-source-'+id)])))
        self.server:ThreadingHTTPServer
    def report(self,phase='baseline',**changes):
        directory=self.out/'receiver';directory.mkdir(exist_ok=True)
        doc:dict[str,Any]=dict(runId='test-window',phase=phase,writtenUnixMs=int(time.time()*1000),sources=[dict(source='test-source-'+id,rateNum=60000,rateDen=1001,report=dict(pass_=True)) for id in ('1','2')])
        for row in doc['sources']:row['report']['pass']=row['report'].pop('pass_')
        doc.update(changes);(directory/(phase+'.json')).write_text(json.dumps(doc))
    def sampler(self):return load().Sampler(self.root,self.profile,self.out,'test-window',probe=self.probe,clock=self.clock)

@contextmanager
def fixture():
    with tempfile.TemporaryDirectory() as tmp:
        f=Fixture(Path(tmp).resolve())
        class Handler(BaseHTTPRequestHandler):
            def log_message(self,*args):pass
            def do_GET(self):
                if self.path!='/api/v1/health' or self.headers.get('x-noplayout-token')!=TOKEN:
                    self.send_response(401);self.end_headers();return
                if f.delay:time.sleep(f.delay)
                f.health['engine']['uptime_ms']+=1
                body=(b'x'*(300*1024) if f.oversize else b'bad JSON' if f.invalid else json.dumps(f.health).encode())
                try:
                    self.send_response_only(f.status)
                    self.send_header('Date',formatdate(time.time()+f.date_offset,usegmt=True))
                    self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
                except (BrokenPipeError,ConnectionResetError):pass
        f.server=ThreadingHTTPServer(('127.0.0.1',0),Handler)
        thread=threading.Thread(target=f.server.serve_forever,kwargs={'poll_interval':.01},daemon=True);thread.start()
        (f.profile/'engine.holder').write_text('pid 100 port '+str(f.server.server_port)+'\n')
        f.report()
        try:yield f
        finally:f.server.shutdown();f.server.server_close();thread.join(timeout=2)

class ObserverTests(unittest.TestCase):
    def test_real_process_probe_resolves_owned_executable_without_arguments(self):
        probe=load().ProcessProbe();rows=probe.snapshot()
        self.assertIn(os.getpid(),rows)
        # Apple's python3 launcher execs the framework Python image; argv[0] is
        # not the loaded executable. Corroborate libproc against independent ps.
        actual=probe.executable(os.getpid()).resolve()
        self.assertTrue(actual.is_file());self.assertEqual(actual,Path(rows[os.getpid()]['exe']).resolve())
    def test_health_role_cannot_adopt_output_as_renderer(self):
        with fixture() as f:
            f.probe.rows[200]['exe']=str(f.root/'bin/noplayout-output')
            with self.assertRaisesRegex(ValueError,'renderer.*executable'):f.sampler().sample('baseline')
    def test_kit_app_parent_is_included_in_playout_memory_root(self):
        with fixture() as f:
            f.probe.rows[99]=dict(ppid=1,birth='kit-app',exe=str(f.root/'bin/noplayout-app'))
            f.probe.rows[100]['ppid']=99
            self.assertEqual(f.sampler().sample('baseline')['playoutPids'],[99])
    def test_record_completion_does_not_double_count_and_second_channel_is_seen(self):
        with fixture() as f:
            sampler=f.sampler();sampler.sample('baseline');f.clock.step()
            record=dict(kind='K2',detectedNs=123,failedInc=1)
            f.health['channels'][1]['supervisor']['records'].append(record)
            self.assertEqual(sampler.sample('baseline')['childRestarts'],1)
            f.clock.step();record['newInc']=7;record['switchedMs']=12
            self.assertEqual(sampler.sample('baseline')['childRestarts'],1)
    def test_cli_missing_stale_and_oversized_fail_named_without_token(self):
        for change,reason in [('missing','missing'),('stale','stale'),('oversized','oversized')]:
            with self.subTest(change=change),fixture() as f:
                f.health['untrustedDetail']=TOKEN
                if change=='missing':del f.health['engine']['pid']
                elif change=='stale':f.date_offset=-20
                else:f.oversize=True
                config=f.out/'observer.json';config.write_text(json.dumps(dict(kit=str(f.root),profile=str(f.profile),output=str(f.out),runId='test-window')))
                result=subprocess.run([sys.executable,str(HERE/'observer.py'),'--config',str(config),'--stream'],input='{"phase":"baseline"}\n',capture_output=True,text=True,timeout=5)
                self.assertNotEqual(result.returncode,0);self.assertIn(reason,result.stderr)
                self.assertNotIn(TOKEN,result.stdout+result.stderr);self.assertEqual(result.stdout,'')
    def test_happy_exact_keys_no_change_zero(self):
        with fixture() as f:
            sampler=f.sampler();a=sampler.sample('baseline');f.clock.step();b=sampler.sample('baseline')
            spec=importlib.util.spec_from_file_location('coload_keys',HERE/'co-load.py');assert spec and spec.loader
            m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
            self.assertEqual(set(a),m.OBSERVER);self.assertEqual(a['childRestarts'],0);self.assertEqual(b['childRestarts'],0)
            self.assertEqual(a['identity'],HEAD);self.assertEqual(a['programRenderers'],4);self.assertEqual(a['editorState'],'stopped');self.assertTrue(a['oraclePassed'])
    def test_each_signal_class_counts_one_interval(self):
        cases=['renderer-pid','renderer-inc','standby-pid','standby-inc','generation','promotion','cold','record','standby-failure','engine-pid','epoch','editor-pid','editor-null','editor-failed']
        for case in cases:
            with self.subTest(case=case),fixture() as f:
                f.health['editor']=dict(state='running',pid=400);f.probe.rows[400]=dict(ppid=100,birth='editor',exe=str(f.root/'bin/noplayout-renderer'))
                sampler=f.sampler();sampler.sample('baseline');f.clock.step();c=f.health['channels'][0];s=c['supervisor']
                if case in ('renderer-pid','standby-pid'):
                    role='renderer' if case=='renderer-pid' else 'standby';old=c[role]['pid'];new=old+500
                    c[role]['pid']=new;s['activePid' if role=='renderer' else 'standbyPid']=new;f.probe.rows[new]=f.probe.rows.pop(old)
                elif case=='renderer-inc':s['activeInc']+=1
                elif case=='standby-inc':s['standbyInc']+=1
                elif case=='generation':s['outputGeneration']+=1
                elif case=='promotion':s['promotions']+=1
                elif case=='cold':s['coldRestores']+=1
                elif case=='record':s['records'].append(dict(kind='K2',detectedNs=123,failedInc=1))
                elif case=='standby-failure':c['recovery']['standby']['launchFailures']=1
                elif case=='epoch':f.health['epoch']='another-epoch'
                elif case=='engine-pid':
                    f.health['engine']['pid']=101;f.probe.rows[101]=f.probe.rows.pop(100)
                    for row in f.probe.rows.values():
                        if row['ppid']==100:row['ppid']=101
                    (f.profile/'engine.holder').write_text('pid 101 port '+str(f.server.server_port)+'\n')
                elif case=='editor-pid':f.health['editor']['pid']=401;f.probe.rows[401]=f.probe.rows.pop(400)
                elif case=='editor-null':f.health['editor']=dict(state='stopped');f.probe.rows.pop(400)
                elif case=='editor-failed':f.health['editor']['state']='failed'
                self.assertEqual(sampler.sample('baseline')['childRestarts'],1)
                f.clock.step();self.assertEqual(sampler.sample('baseline')['childRestarts'],1)
    def test_many_signals_one_interval_then_cumulative(self):
        with fixture() as f:
            sampler=f.sampler();sampler.sample('baseline');f.clock.step();s=f.health['channels'][0]['supervisor']
            s.update(activeInc=5,standbyInc=6,outputGeneration=7,promotions=3,coldRestores=2)
            self.assertEqual(sampler.sample('baseline')['childRestarts'],1)
            f.clock.step();s['coldRestores']=3;row=sampler.sample('baseline')
            self.assertEqual(row['childRestarts'],2);self.assertEqual(row['recoveries'],6)
    def test_helper_churn_is_separate_not_a_key_or_restart(self):
        with fixture() as f:
            sampler=f.sampler();sampler.sample('baseline');f.clock.step()
            f.probe.rows[999]=dict(ppid=200,birth='helper-birth',exe='CEF helper')
            row=sampler.sample('baseline');self.assertEqual(row['childRestarts'],0);self.assertNotIn('helperChurn',row)
            log=[json.loads(x) for x in (f.out/'helper-churn.jsonl').read_text().splitlines()]
            self.assertTrue(log[-1]['helperChurn'])
    def test_missing_each_required_health_fact_is_named_failure(self):
        for route in [('epoch',),('engine','pid'),('engine','previewMonitorsEffective'),('channels',),('editor','state'),('channels',0,'format','rate_den'),('channels',0,'supervisor','records'),('channels',0,'recovery','standby','launchFailures')]:
            with self.subTest(route=route),fixture() as f:
                parent=f.health
                for key in route[:-1]:parent=parent[key]
                del parent[route[-1]]
                with self.assertRaisesRegex(ValueError,'missing'):f.sampler().sample('baseline')
    def test_gap_timeout_stale_oversized_unparseable_and_failed_http(self):
        with fixture() as f:
            sampler=f.sampler();sampler.sample('baseline');f.clock.step(2.6)
            with self.assertRaisesRegex(ValueError,'stale.*gap'):sampler.sample('baseline')
        for attr,value,reason in [('delay',1.0,'timeout'),('date_offset',-20,'stale'),('oversize',True,'oversized'),('invalid',True,'unparseable'),('status',500,'status')]:
            with self.subTest(attr=attr),fixture() as f:
                setattr(f,attr,value);sampler=f.sampler()
                with self.assertRaisesRegex(ValueError,reason):sampler.sample('baseline')
                with self.assertRaisesRegex(ValueError,'previous.*failed'):sampler.sample('baseline')
    def test_identity_mismatch_and_path_outside_kit(self):
        with fixture() as f:
            (f.root/'bin/noplayout-engine').write_bytes(b'wrong')
            with self.assertRaisesRegex(ValueError,'identity.*hash'):f.sampler().sample('baseline')
        with fixture() as f:
            f.probe.rows[100]['exe']=sys.executable
            with self.assertRaisesRegex(ValueError,'identity.*kit'):f.sampler().sample('baseline')
    def test_idle_with_live_editor_is_inconsistent(self):
        with fixture() as f:
            f.probe.rows[400]=dict(ppid=100,birth='hidden-editor',exe=str(f.root/'bin/noplayout-renderer'))
            with self.assertRaisesRegex(ValueError,'editor.*inconsistent'):f.sampler().sample('baseline')
    def test_oracle_run_phase_source_rate_freshness_and_pass(self):
        cases=[('runId','other','run'),('phase','edit','phase'),('writtenUnixMs',0,'stale')]
        for key,value,reason in cases:
            with self.subTest(key=key),fixture() as f:
                path=f.out/'receiver/baseline.json';doc=json.loads(path.read_text());doc[key]=value;path.write_text(json.dumps(doc))
                with self.assertRaisesRegex(ValueError,reason):f.sampler().sample('baseline')
        for field,value,reason in [('source','wrong','source'),('rateNum',25,'rate')]:
            with fixture() as f:
                path=f.out/'receiver/baseline.json';doc=json.loads(path.read_text());doc['sources'][0][field]=value;path.write_text(json.dumps(doc))
                with self.assertRaisesRegex(ValueError,reason):f.sampler().sample('baseline')
        with fixture() as f:
            path=f.out/'receiver/baseline.json';doc=json.loads(path.read_text());doc['sources'][0]['report']['pass']=False;path.write_text(json.dumps(doc))
            self.assertFalse(f.sampler().sample('baseline')['oraclePassed'])
    def test_stream_cli_does_not_print_nonhex_token_or_untrusted_errors(self):
        with fixture() as f:
            config=f.out/'observer.json';config.write_text(json.dumps(dict(kit=str(f.root),profile=str(f.profile),output=str(f.out),runId='test-window')))
            f.status=500
            result=subprocess.run([sys.executable,str(HERE/'observer.py'),'--config',str(config),'--stream'],input='{"phase":"baseline"}\n',text=True,capture_output=True,timeout=5)
            self.assertNotEqual(result.returncode,0);self.assertIn('health status',result.stderr)
            self.assertNotIn(TOKEN,result.stdout+result.stderr);self.assertEqual(result.stdout,'')

if __name__=='__main__':unittest.main()

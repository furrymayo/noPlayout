"""Hermetic cleanup/signal controls, not real Docker/browser acceptance evidence."""
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import patch
import thirdparty as m

CID='a'*64
IMAGE='sha256:'+'b'*64
NONCE='unit'
NAME='m5k-f7-'+NONCE

def info(owner=NONCE):
    return dict(Id=CID,Name='/'+NAME,Config=dict(Labels={'noplayout.m5k.owner':owner}))

class Child:
    def __init__(self,fail=False):self.finished=False;self.terminated=False;self.fail=fail
    def poll(self):return 0 if self.finished else None
    def terminate(self):self.terminated=True;self.finished=True
    def wait(self,timeout):
        if self.fail:raise subprocess.TimeoutExpired('unit-child',timeout)
        self.finished=True;return 0
    def kill(self):self.finished=True

class CleanupTests(unittest.TestCase):
    def test_docker_client_cannot_forward_a_signal_instead_of_verified_cleanup(self):
        self.assertIn('--sig-proxy=false',m.command(NAME,IMAGE,'unit-cid',NONCE))
    def run_case(self,out):
        out.mkdir();(out/'container.cid').write_text(CID)
        return m.OwnedRun(out,NAME,IMAGE,NONCE)
    def test_real_sigterm_unwinds_owned_cleanup_writes_receipt_and_restores_handler(self):
        old=signal.getsignal(signal.SIGTERM)
        with tempfile.TemporaryDirectory() as tmp:
            out=Path(tmp)/'run';run=self.run_case(out);child=Child()
            with patch.object(m,'inspect',side_effect=[info(),None]),patch.object(m.subprocess,'run') as called:
                with run:
                    run.server=child
                    os.kill(os.getpid(),signal.SIGTERM)
                self.assertEqual(called.call_count,1)
                self.assertEqual(called.call_args.args[0],['docker','stop','--time','5',CID])
            result=json.loads((out/'result.json').read_text())
            self.assertEqual(result['verdict'],'FAIL');self.assertTrue(result['removed'])
            self.assertEqual(result['interruptedSignal'],signal.SIGTERM)
            self.assertEqual(run.exit_code,128+signal.SIGTERM)
            self.assertTrue(child.finished)
        self.assertEqual(signal.getsignal(signal.SIGTERM),old)
    def test_interruption_before_cid_publication_checks_only_exact_name_and_nonce(self):
        with tempfile.TemporaryDirectory() as tmp:
            out=Path(tmp)/'run';out.mkdir();run=m.OwnedRun(out,NAME,IMAGE,NONCE)
            with patch.object(m,'inspect',side_effect=[info(),None]) as inspected,patch.object(m.subprocess,'run') as called:
                with run:raise KeyboardInterrupt()
                self.assertEqual(inspected.call_args_list[0].args,(NAME,))
                self.assertEqual(called.call_args.args[0][-1],CID)
            self.assertTrue(json.loads((out/'result.json').read_text())['removed'])
    def test_foreign_owner_is_never_touched_or_reported_removed(self):
        with tempfile.TemporaryDirectory() as tmp:
            out=Path(tmp)/'run';run=self.run_case(out)
            with patch.object(m,'inspect',return_value=info('foreign')),patch.object(m.subprocess,'run') as called:
                with run:raise ValueError('unit failure')
                called.assert_not_called()
            result=json.loads((out/'result.json').read_text())
            self.assertFalse(result['removed']);self.assertEqual(result['verdict'],'FAIL')
            self.assertIn('ownership',str(result['cleanupErrors']))
    def test_cleanup_failure_does_not_skip_local_child_reap_or_final_receipt(self):
        with tempfile.TemporaryDirectory() as tmp:
            out=Path(tmp)/'run';run=self.run_case(out);server=Child();browser=Child()
            with patch.object(m,'inspect',return_value=info()),patch.object(m.subprocess,'run',side_effect=subprocess.CalledProcessError(1,['unit'])):
                with run:
                    run.server=server;run.smoke=browser
                    raise SystemExit(1)
            result=json.loads((out/'result.json').read_text())
            self.assertEqual(result['verdict'],'FAIL');self.assertFalse(result['removed'])
            self.assertTrue(result['cleanupErrors']);self.assertTrue(server.finished);self.assertTrue(browser.finished)
    def test_repeated_termination_during_cleanup_does_not_abort_cleanup(self):
        with tempfile.TemporaryDirectory() as tmp:
            out=Path(tmp)/'run';run=self.run_case(out)
            def stop(*args,**kwargs):os.kill(os.getpid(),signal.SIGTERM)
            with patch.object(m,'inspect',side_effect=[info(),None]),patch.object(m.subprocess,'run',side_effect=stop):
                with run:os.kill(os.getpid(),signal.SIGTERM)
            self.assertTrue(json.loads((out/'result.json').read_text())['removed'])
    def test_normal_success_also_reaps_owned_resource(self):
        with tempfile.TemporaryDirectory() as tmp:
            out=Path(tmp)/'run';run=self.run_case(out)
            with patch.object(m,'inspect',side_effect=[info(),None]),patch.object(m.subprocess,'run'):
                with run:run.report.update(verdict='PASS',smokeExit=0)
            self.assertEqual(run.exit_code,0)
            self.assertTrue(json.loads((out/'result.json').read_text())['removed'])
    def test_inspect_daemon_failure_is_not_evidence_of_absence(self):
        result=subprocess.CompletedProcess(['unit'],1,'','daemon unavailable')
        with patch.object(m.subprocess,'run',return_value=result),self.assertRaisesRegex(ValueError,'inspect'):
            m.inspect(CID)
    def test_unexpected_backend_error_still_seals_failure_and_restores_signals(self):
        old=signal.getsignal(signal.SIGTERM)
        with tempfile.TemporaryDirectory() as tmp:
            out=Path(tmp)/'run';run=self.run_case(out)
            with patch.object(m,'inspect',side_effect=RuntimeError('unit backend error')):
                with run:raise ValueError('unit primary error')
            result=json.loads((out/'result.json').read_text())
            self.assertEqual(result['verdict'],'FAIL');self.assertFalse(result['removed'])
            self.assertTrue(result['cleanupErrors'])
        self.assertEqual(signal.getsignal(signal.SIGTERM),old)
    def test_supervisor_sigterm_to_a_separate_process_finishes_cleanup_and_receipt(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp);out=root/'owned';helper=root/'probe.py'
            helper.write_text('import sys,signal\nfrom pathlib import Path\nfrom unittest.mock import patch\nsys.path.insert(0,'+repr(str(Path(m.__file__).parent))+')\nimport thirdparty as m\nout=Path(sys.argv[1]);out.mkdir()\nnonce="unit";cid="a"*64;name="m5k-f7-unit"\n(out/"container.cid").write_text(cid)\nrun=m.OwnedRun(out,name,"sha256:"+"b"*64,nonce)\ninfo=dict(Id=cid,Name="/"+name,Config=dict(Labels={"noplayout.m5k.owner":nonce}))\nwith patch.object(m,"inspect",side_effect=[info,None]),patch.object(m.subprocess,"run"):\n with run:\n  (out/"ready").touch()\n  signal.pause()\nraise SystemExit(run.exit_code)\n')
            with (root/'child.log').open('w') as log:
                child=subprocess.Popen([sys.executable,str(helper),str(out)],stdout=log,stderr=subprocess.STDOUT)
                try:
                    deadline=time.monotonic()+20
                    while not (out/'ready').exists():
                        if child.poll() is not None:self.fail('signal probe exited before ready')
                        if time.monotonic()>=deadline:self.fail('signal probe not ready')
                        time.sleep(.01)
                    child.send_signal(signal.SIGTERM)
                    self.assertEqual(child.wait(timeout=20),128+signal.SIGTERM)
                finally:
                    if child.poll() is None:child.kill();child.wait(timeout=5)
            result=json.loads((out/'result.json').read_text())
            self.assertTrue(result['removed']);self.assertEqual(result['interruptedSignal'],signal.SIGTERM)

if __name__=='__main__':unittest.main()

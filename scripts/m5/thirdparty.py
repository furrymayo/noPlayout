#!/usr/bin/env python3
"""Own one short-lived, loopback-only pinned ograf-server; never stop other containers."""
import argparse
import json
import os
from pathlib import Path
import re
import signal
import stat
import subprocess
import time
import urllib.error
import urllib.request
import uuid
from typing import Any
from capture_storage import atomic_json

def docker_status(socket=None):
    socket=socket or Path.home()/'.orbstack/run/docker.sock'
    try:mode=socket.stat().st_mode;present=True;is_socket=stat.S_ISSOCK(mode)
    except FileNotFoundError:present=False;is_socket=False
    return dict(verdict='AVAILABLE' if is_socket else 'INFRA_BLOCKED_DOCKER',socketPath=str(socket),socketPresent=present,socketIsSocket=is_socket,check='filesystem stat only; no start, restart or reconfiguration')

def command(name,image,cid,nonce):
    if not re.fullmatch(r'm5k-[a-z0-9-]+',name) or not re.fullmatch(r'sha256:[0-9a-f]{64}',image):raise ValueError('owned name and immutable image ID required')
    return ['docker','run','--rm','--sig-proxy=false','--name',name,'--label','noplayout.m5k.owner='+nonce,'--cidfile',str(cid),'-p','127.0.0.1::8080',image,'timeout','180','node','dist/main.js']

def quiet():
    script=os.environ.get('NOPLAYOUT_M5_QUIET_WINDOW')
    if not script:raise ValueError('explicit Studio quiet waiter required')
    while True:
        result=subprocess.call(['bash',script])
        if result==0:return
        if result!=75:raise ValueError('quiet waiter failed')

def inspect(cid):
    result=subprocess.run(['docker','inspect',cid],capture_output=True,text=True,timeout=20)
    if result.returncode==0:return json.loads(result.stdout)[0]
    if any(line.lower().startswith(('error: no such object:','error: no such container:')) for line in result.stderr.splitlines()):return None
    raise ValueError('container inspect failed; absence/removal not verified')

class RunInterrupted(BaseException):
    def __init__(self,sig):self.sig=sig;super().__init__('interrupted by signal '+str(sig))

class OwnedRun:
    """Catchable exits unwind once; SIGKILL/host loss cannot run a Python finally."""
    def __init__(self,out,name,image,nonce):
        self.out=out;self.name=name;self.nonce=nonce;self.cid=out/'container.cid'
        self.server:Any=None;self.smoke:Any=None;self.cleaning=False;self.launching=False
        self.interrupted=None;self.handlers={};self.exit_code=1
        self.report:dict[str,Any]=dict(verdict='FAIL',sourceCommit='7a5bc8876d434df1cc3d05624c865aa8dfab39d2',image=image,name=name,removed=False,cleanupErrors=[])
    def __enter__(self):
        self.handlers={sig:signal.signal(sig,self.interrupt) for sig in (signal.SIGTERM,signal.SIGINT,signal.SIGHUP)}
        return self
    def interrupt(self,sig,frame):
        if self.interrupted is None:self.interrupted=sig
        if not self.cleaning and not self.launching:raise RunInterrupted(sig)
    def spawn(self,kind,argv,log):
        # Defer catchable interruption until the owned local child is registered.
        self.launching=True
        try:setattr(self,kind,subprocess.Popen(argv,stdout=log,stderr=subprocess.STDOUT,start_new_session=True))
        finally:self.launching=False
        if self.interrupted is not None:raise RunInterrupted(self.interrupted)
    def reap(self,child,label):
        if child is None:return
        try:
            if child.poll() is None:child.terminate()
            try:code=child.wait(timeout=20)
            except subprocess.TimeoutExpired:child.kill();code=child.wait(timeout=5)
            self.report[label+'CleanupExit']=code
        except Exception as error:
            self.report['cleanupErrors'].append(label+' reap failed: '+type(error).__name__)
    def cleanup(self):
        # Closing the local Node client cannot stand in for verified container removal.
        self.reap(self.smoke,'smoke')
        try:
            target=self.cid.read_text().strip() if self.cid.is_file() else self.name
            if target!=self.name and not re.fullmatch(r'[0-9a-f]{64}',target):raise ValueError('invalid owned container id')
            info=inspect(target)
            deadline=time.monotonic()+35
            while info is None and self.server is not None and self.server.poll() is None:
                if time.monotonic()>=deadline:raise ValueError('owned creation unsettled; removal not verified')
                time.sleep(.1);info=inspect(target)
            if info is not None:
                owned=info.get('Id','')
                if not re.fullmatch(r'[0-9a-f]{64}',owned) or info.get('Name')!='/'+self.name or info.get('Config',{}).get('Labels',{}).get('noplayout.m5k.owner')!=self.nonce or (target!=self.name and owned!=target):raise ValueError('container ownership mismatch; no lifecycle action')
                subprocess.run(['docker','stop','--time','5',owned],capture_output=True,timeout=20,check=True)
                if inspect(owned) is not None:raise ValueError('owned removal not verified')
            self.report['removed']=True
        except (OSError,ValueError,subprocess.SubprocessError) as error:
            self.report['cleanupErrors'].append('container cleanup failed: '+str(error))
        finally:
            # Docker client has signal proxy disabled: local reaping never forwards
            # a fallback lifecycle signal when ownership/approval/cleanup failed.
            self.reap(self.server,'server')
    def __exit__(self,kind,error,traceback):
        self.cleaning=True
        if kind is not None:self.report.update(verdict='FAIL',reason=str(error) or kind.__name__)
        try:
            try:self.cleanup()
            except Exception as cleanup_error:
                self.report['removed']=False
                self.report['cleanupErrors'].append('unexpected cleanup failure: '+type(cleanup_error).__name__)
            if self.interrupted is not None:self.report.update(verdict='FAIL',interruptedSignal=self.interrupted)
            if not self.report['removed'] or self.report['cleanupErrors']:self.report['verdict']='FAIL'
            self.exit_code=128+self.interrupted if self.interrupted is not None else (0 if self.report['verdict']=='PASS' else 1)
            self.report['exitCode']=self.exit_code
            pending=self.out/'result.pending';pending.write_text(json.dumps(self.report,indent=2)+'\n');pending.rename(self.out/'result.json')
        finally:
            for sig,handler in self.handlers.items():signal.signal(sig,handler)
        return True

def main():
    parser=argparse.ArgumentParser();parser.add_argument('fixture',type=Path);parser.add_argument('output',type=Path);args=parser.parse_args()
    out=args.output;out.mkdir(parents=True,exist_ok=False);nonce=uuid.uuid4().hex;name='m5k-f7-'+nonce
    status=docker_status();atomic_json(out/'docker-check.json',status)
    if status['verdict']=='INFRA_BLOCKED_DOCKER':
        atomic_json(out/'result.json',dict(verdict='INFRA_BLOCKED_DOCKER',dockerCheck=status,captureStarted=False,qualification=False))
        return 0
    # This exact image was built in Robin's executed source-pinned recipe; refuse a retag.
    image=subprocess.check_output(['docker','image','inspect','noplayout-m5-ograf:7a5bc88','--format','{{.Id}}'],text=True).strip()
    if image!='sha256:8c14200dad54afc18d3998774e5036e07818dc950b15170336867a8319daece3':raise ValueError('image differs from Robin executed recipe; do not trust a mutable tag')
    run=OwnedRun(out,name,image,nonce)
    with run:
        quiet()
        with (out/'server.log').open('xb') as log:
            run.spawn('server',command(name,image,run.cid,nonce),log)
            if run.server is None:raise ValueError('owned server child was not registered')
            deadline=time.monotonic()+35;port=None
            while time.monotonic()<deadline:
                if run.server.poll() is not None:raise ValueError('owned server exited before readiness')
                if run.cid.is_file():
                    info=inspect(run.cid.read_text().strip())
                    if info:
                        if info['Config']['Labels'].get('noplayout.m5k.owner')!=nonce:raise ValueError('container ownership mismatch')
                        bindings=info['NetworkSettings']['Ports'].get('8080/tcp')
                        if bindings:
                            if len(bindings)!=1 or bindings[0]['HostIp']!='127.0.0.1':raise ValueError('non-loopback publication refused')
                            port=int(bindings[0]['HostPort'])
                            try:
                                with urllib.request.urlopen('http://127.0.0.1:'+str(port)+'/api/ograf/v1/renderers',timeout=1) as response:
                                    if response.status==200:break
                            except (OSError,urllib.error.URLError):pass
                time.sleep(.1)
            else:raise ValueError('owned server did not become ready')
            quiet()
            root=Path(__file__).resolve().parents[2]
            with (out/'smoke.log').open('xb') as smoke:
                run.spawn('smoke',['node',str(root/'tests/third-party/ograf-server/smoke.mjs'),'http://127.0.0.1:'+str(port),str(args.fixture/'export.zip'),str(args.fixture/'F7-expectations.json'),str(out/'browser')],smoke)
                if run.smoke is None:raise ValueError('owned smoke child was not registered')
                run.report['smokeExit']=run.smoke.wait(timeout=150)
            if run.report['smokeExit']:raise ValueError('actual F7 third-party smoke failed; original result and pixels retained')
            run.report['verdict']='PASS'
    print(json.dumps(run.report,indent=2))
    return run.exit_code
if __name__=='__main__':raise SystemExit(main())

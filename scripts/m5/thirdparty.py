#!/usr/bin/env python3
"""Own one short-lived, loopback-only pinned ograf-server; never stop other containers."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import time
import urllib.error
import urllib.request
import uuid
from typing import Any

def command(name,image,cid,nonce):
    if not re.fullmatch(r'm5k-[a-z0-9-]+',name) or not re.fullmatch(r'sha256:[0-9a-f]{64}',image):raise ValueError('owned name and immutable image ID required')
    return ['docker','run','--rm','--name',name,'--label','noplayout.m5k.owner='+nonce,'--cidfile',str(cid),'-p','127.0.0.1::8080',image,'timeout','180','node','dist/main.js']

def quiet():
    script=os.environ.get('NOPLAYOUT_M5_QUIET_WINDOW')
    if not script:raise ValueError('explicit Studio quiet waiter required')
    while True:
        result=subprocess.call(['bash',script])
        if result==0:return
        if result!=75:raise ValueError('quiet waiter failed')

def inspect(cid):
    result=subprocess.run(['docker','inspect',cid],capture_output=True,text=True)
    return json.loads(result.stdout)[0] if result.returncode==0 else None

def main():
    parser=argparse.ArgumentParser();parser.add_argument('fixture',type=Path);parser.add_argument('output',type=Path);args=parser.parse_args()
    out=args.output;out.mkdir(parents=True,exist_ok=False);nonce=uuid.uuid4().hex;name='m5k-f7-'+nonce
    # This exact image was built in Robin's executed source-pinned recipe; refuse a retag.
    image=subprocess.check_output(['docker','image','inspect','noplayout-m5-ograf:7a5bc88','--format','{{.Id}}'],text=True).strip()
    if image!='sha256:8c14200dad54afc18d3998774e5036e07818dc950b15170336867a8319daece3':raise ValueError('image differs from Robin executed recipe; do not trust a mutable tag')
    cid=out/'container.cid';report:dict[str,Any]=dict(verdict='FAIL',sourceCommit='7a5bc8876d434df1cc3d05624c865aa8dfab39d2',image=image,name=name,removed=False)
    quiet()
    with (out/'server.log').open('xb') as log:
        child=subprocess.Popen(command(name,image,cid,nonce),stdout=log,stderr=log)
        try:
            deadline=time.monotonic()+35;port=None
            while time.monotonic()<deadline:
                if child.poll() is not None:raise ValueError('owned server exited before readiness')
                if cid.is_file():
                    info=inspect(cid.read_text().strip())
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
                checked=subprocess.run(['node',str(root/'tests/third-party/ograf-server/smoke.mjs'),'http://127.0.0.1:'+str(port),str(args.fixture/'export.zip'),str(args.fixture/'F7-expectations.json'),str(out/'browser')],stdout=smoke,stderr=subprocess.STDOUT,timeout=150)
            report['smokeExit']=checked.returncode
            if checked.returncode:raise ValueError('actual F7 third-party smoke failed; original result and pixels retained')
            report['verdict']='PASS'
        except (OSError,ValueError,subprocess.SubprocessError) as error:report['reason']=str(error)
        finally:
            if cid.is_file():
                owned=cid.read_text().strip();info=inspect(owned)
                if info and info['Config']['Labels'].get('noplayout.m5k.owner')==nonce:
                    subprocess.run(['docker','stop','--time','5',owned],capture_output=True,timeout=20,check=True)
                report['removed']=inspect(owned) is None
            try:child.wait(timeout=20)
            except subprocess.TimeoutExpired:child.terminate();child.wait(timeout=5)
            if not report['removed']:report.update(verdict='FAIL',cleanup='owned removal not verified')
    (out/'result.json').write_text(json.dumps(report,indent=2)+'\n');print(json.dumps(report,indent=2))
    return 0 if report['verdict']=='PASS' else 1
if __name__=='__main__':raise SystemExit(main())

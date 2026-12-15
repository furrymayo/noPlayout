#!/usr/bin/env python3
"""Real-capture acceptance adapter. Lossless preflight is not NDI/four-plane qualification."""
import argparse
from contextlib import contextmanager
import hashlib
import ipaddress
import json
import math
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time
import urllib.error
import urllib.request
from urllib.parse import urlsplit
from unittest.mock import patch
import zipfile
import uuid

ROOT=Path(__file__).resolve().parents[2]

def capture_action(receipt,png):
    value=receipt.get('m5IdentityAction')
    if type(value) is not int or not 0<=value<=0xffffffff:raise ValueError('capture action missing/invalid; no status/program/counter substitution')
    if not png.startswith(b'\x89PNG\r\n\x1a\n') or hashlib.sha256(png).hexdigest()!=receipt.get('hash'):raise ValueError('capture artifact hash mismatch')
    return value

def target_us(milliseconds):
    if type(milliseconds) not in (int,float) or not math.isfinite(milliseconds) or not 0<=milliseconds<=9007199254740:
        raise ValueError('declared capture target is not a bounded finite millisecond value')
    return math.floor(milliseconds*1000+.5)

def profile_path(fixture):
    from registry import FIXTURE_IDS
    if fixture not in FIXTURE_IDS:raise ValueError('unknown fixture for owned profile')
    return Path(os.environ['TMPDIR'])/('pair-'+uuid.uuid4().hex+'-'+fixture)

def write(path,value):path.write_text(json.dumps(value,indent=2)+'\n')

def quiet():
    from evidence import quiet as wait
    wait()

@contextmanager
def engine(binary,profile,registry,out,seed):
    from identity_native import environment,settings,stop
    from api_author import Client
    quiet();port=settings(profile);env=environment(profile)
    (profile/'editor').mkdir();shutil.copytree(seed,profile/'editor/designed')
    env.update(NOPLAYOUT_M5_IDENTITY_REGISTRY=str(registry),NOPLAYOUT_M5_TEST_HOOKS='1',__NOPLAYOUT_M5_IDENTITY='1',NOPLAYOUT_DUMP_PAINTS=str(out/'dump'),NOPLAYOUT_DUMP_CROP='0,0,1920,1080',NOPLAYOUT_DUMP_AFTER=str(out/'capture-start'))
    log_path=out/'engine.log'
    with log_path.open('xb') as log:
        child=subprocess.Popen([str(binary)],env=env,stdout=log,stderr=log,start_new_session=True)
        try:
            end=time.monotonic()+60
            while time.monotonic()<end:
                if child.poll() is not None:raise ValueError('owned adapter engine exited before startup')
                token_path=profile/'engine.token'
                if token_path.is_file():
                    client=Client(port,token_path.read_text().strip());client.profile=profile
                    try:
                        if client.request('health','GET','/api/v1/health')['engine']['pid']!=child.pid:raise ValueError('adapter engine PID mismatch')
                        origins=set(re.findall(r'noplayout-renderer: program page (http://\S+)/host/renderer\.html\?',log_path.read_text(errors='replace')))
                        if len(origins)!=1:time.sleep(.1);continue
                        origin=urlsplit(origins.pop())
                        if origin.scheme!='http' or not ipaddress.ip_address(origin.hostname).is_loopback or origin.port is None:raise ValueError('private renderer listener is not loopback')
                        internal=Client(origin.port,client.token)
                        if internal.request('internalHealth','GET','/api/v1/health')['engine']['pid']!=child.pid:raise ValueError('private listener PID mismatch')
                        break
                    except urllib.error.URLError:pass
                time.sleep(.1)
            else:raise ValueError('adapter startup bound exceeded')
            env['NOPLAYOUT_UI_TOKEN']=client.token
            def ctl(*args):
                result=subprocess.run([str(binary),'ctl','--port',str(origin.port),*map(str,args)],env=env,capture_output=True,timeout=30)
                if result.returncode:raise ValueError('owned playout API command failed; no token or raw response logged')
                return json.loads(result.stdout)
            yield client,ctl
        finally:stop(child)

def bridge(case,mode):
    quiet();env=dict(os.environ,NOPLAYOUT_M5_PAIR_DIR=str(case),NOPLAYOUT_M5_PAIR_MODE=mode)
    log=case/(mode+'-judge.log')
    with log.open('xb') as stream:
        result=subprocess.run(['cargo','test','--locked','-p','noplayout-oracle','--test','m5_capture_pair','native_capture_receipt_pair','--','--exact','--ignored','--nocapture'],cwd=ROOT,env=env,stdout=stream,stderr=subprocess.STDOUT)
    text=log.read_text();rows=re.findall(r'M5_CAPTURE_JSON (\{[^\n]+\})',text)
    if len(rows)!=1:raise ValueError('native capture bridge failed; original log retained')
    value=json.loads(rows[0]);value['processExitCode']=result.returncode
    return value

def paired_dump(out):
    gate=out/'capture-start';gate.touch()
    try:
        deadline=time.monotonic()+10
        while time.monotonic()<deadline:
            indices=list((out/'dump').rglob('fill.jsonl'))
            if len(indices)==1:
                fill_path=indices[0];key_path=fill_path.with_name('key.jsonl')
                if key_path.is_file():
                    def rows(path):
                        return [json.loads(line) for line in path.read_bytes().rsplit(b'\n',1)[0].splitlines()]
                    fills=rows(fill_path);keys={r['k']:r for r in rows(key_path)}
                    pairs=[(f,keys[f['k']]) for f in fills if f['k'] in keys and f['tc']==keys[f['k']]['tc']]
                    if len(pairs)>=3:
                        f,k=pairs[-1];base=fill_path.parent
                        shutil.copy2(base/'fill'/f"{f['k']:08}.raw",out/'program.fill')
                        shutil.copy2(base/'key'/f"{k['k']:08}.raw",out/'program.key')
                        write(out/'program.json',dict(fill=f,key=k,pairCount=len(pairs)))
                        return
            time.sleep(.05)
        raise ValueError('no complete independent FILL/KEY pair before bound')
    finally:gate.unlink(missing_ok=True)

def editor_capture(client,out,manifest,segment,time_us):
    from api_author import start_viewer,stop_viewer,wait_loaded
    marker=manifest['v_noplayout_designed'];base='/api/v1/editor'
    saved=client.request('editorDocument','GET',base+'/documents/'+marker['documentId'])
    if saved['revision']!=marker['documentRevision']:raise ValueError('saved editor revision differs')
    document=saved['document'];quiet()
    opened=client.request('editorStart','POST',base+'/preview/leases',dict(sourceKind='designed',documentId=document['id'],documentRevision=saved['revision'],requestId='start',editSequence=1,raster=document['raster']))
    path=base+'/preview/leases/'+opened['leaseId'];identity=dict(leaseId=opened['leaseId'],documentRevision=saved['revision'],requestId='load',editSequence=1)
    viewer=None
    try:
        quiet();viewer=start_viewer(client,opened['leaseId'],out)
        client.request('editorLoad','POST',path+'/load',dict(identity,kind='load',document=document))
        loaded=wait_loaded(client,path,identity)
        receipt=client.request('captureAtDecodedTime','POST',path+'/capture',dict(identity,draftHash=loaded['draftHash'],requestId='capture',kind='capture',format='png',clean=True,segmentId=segment,timeMs=time_us/1000))
        png=client.request('captureArtifact','GET',receipt['downloadUrl'])
        action=capture_action(receipt,png)
        (out/'editor.png').write_bytes(png);write(out/'editor-receipt.json',receipt)
        return action
    finally:
        try:client.request('editorStop','POST',path+'/stop',dict(identity,kind='stop'))
        finally:stop_viewer(viewer)

def author_all(out):
    import api_author
    original=api_author.engine;seeds=[]
    @contextmanager
    def recorded(*args):
        with original(*args) as client:
            if args[1].name=='author':seeds.append(client.profile/'editor/designed')
            yield client
    with patch.object(api_author,'engine',recorded),patch.object(sys,'argv',['api_author.py','--output',str(out)]):
        if api_author.main()!=0:raise ValueError('real authoring failed; retained')
    if len(seeds)!=1:raise ValueError('owned authoring document seed unknown')
    return seeds[0]

def preflight(authored,seed,hook,out,fixtures):
    registry=authored/'identity-registry.json';binding=json.loads(registry.read_text());results=[]
    for fixture in fixtures:
        profile=profile_path(fixture)
        case=out/fixture;case.mkdir();receipt=json.loads((authored/fixture/'receipt.json').read_text());manifest=receipt['manifest']
        entry=next(r for r in binding['documents'] if r['documentId']==receipt['documentId'])
        with zipfile.ZipFile(authored/fixture/'export.zip') as archive:doc=json.loads(archive.read('noplayout.designed.json'))
        with engine(hook,profile,registry,case,seed) as (client,ctl):
            imported=ctl('import',authored/fixture/'export.zip');loaded=ctl('load','10',imported['manifestUrl'])
            played=ctl('play','10','--goto','0','--skip')
            if loaded['result']['statusCode']!=200 or played['result']['statusCode']!=200:raise ValueError('real playout action refused')
            write(case/'program-actions.json',dict(load=loaded,play=played))
            paired_dump(case);observed=bridge(case,'decode')['decoded']
            segment=doc['segments'][0]['id']
            expected=dict(fixture=entry['fixture'],revision=receipt['revision'],action=played['dispatched']['seq'],segment=entry['segments'][segment],timeUs=observed['timeUs'])
            if observed!=expected:raise ValueError('captured program identity differs from real registry/action receipt')
            action=editor_capture(client,case,manifest,segment,observed['timeUs'])
            write(case/'sample.json',dict(expected=expected,expectedEditorAction=action,targetUs=target_us(doc['segments'][0]['durationMs']),rateNum=doc['raster']['frameRate']['numerator'],rateDen=doc['raster']['frameRate']['denominator']))
        value=bridge(case,'pair');results.append(dict(fixture=fixture,**value));write(out/'preflight.json',results)
        if value['verdict']!='PASS':raise ValueError('actual lossless judge failed; STOP product/source diagnosis, no threshold or pixel edit')
    return results

def main():
    p=argparse.ArgumentParser();p.add_argument('--output',type=Path,required=True);p.add_argument('--hook',type=Path,required=True);p.add_argument('--fixtures',default='F1,F4');a=p.parse_args()
    out=a.output;out.mkdir(parents=True,exist_ok=False)
    seed=author_all(out/'authored')
    cases=out/'lossless';cases.mkdir()
    result=preflight(out/'authored',seed,a.hook,cases,a.fixtures.split(','))
    print(json.dumps(dict(evidence='lossless preflight only',results=result)))
if __name__=='__main__':main()

#!/usr/bin/env python3
"""ADR0184 owned Studio native driver. No builds, remote access, synthetic frames or profile discovery.
Run only after the required quiet-window gate. Rust m5_program_cef decodes these unmodified dumps.
"""
import argparse

from contextlib import contextmanager
import hashlib
import io
import json
import os
from pathlib import Path
import ipaddress
import re
import signal
import socket
import subprocess
import time
import urllib.error
import urllib.request
from urllib.parse import urlsplit
import uuid
import zipfile
from api_author import Client, build_document, start_viewer, stop_viewer, wait_loaded
from run import test_settings

ROOT = Path(__file__).resolve().parents[2]

def write(path, value):
    path.write_text(json.dumps(value, indent=2) + '\n')

def quiet():
    gate=os.environ['NOPLAYOUT_IDENTITY_QUIET_GATE']
    while True:
        result=subprocess.run(['bash',gate])
        if result.returncode!=75:break
    if result.returncode:raise RuntimeError('quiet-window gate failed; no native launch')

def environment(profile):
    env = {k:v for k,v in os.environ.items() if not k.startswith('NOPLAYOUT_')}
    binary = ROOT/'target/debug'
    env.update(NOPLAYOUT_DATA_DIR=str(profile), NOPLAYOUT_HOST_DIR=str(ROOT/'web/dist/host'),
        NOPLAYOUT_RENDERER=str(binary/'noplayout-renderer.app/Contents/MacOS/noplayout-renderer'),
        NOPLAYOUT_OUTPUT=str(binary/'noplayout-output'))
    return env

def settings(profile):
    profile.mkdir()
    with socket.socket() as reserve:
        reserve.bind(('127.0.0.1',0)); port=reserve.getsockname()[1]
    value=test_settings(ROOT/'scripts/lib/show-kit.py',port)
    value['channels']=value['channels'][:1]
    value['channels'][0]['ndi']['enabled']=False
    write(profile/'settings.json',value)
    return port

def stop(child):
    try:os.killpg(child.pid,signal.SIGTERM)
    except ProcessLookupError:pass
    try: child.wait(timeout=15)
    except subprocess.TimeoutExpired:
        os.killpg(child.pid,signal.SIGKILL);child.wait()

@contextmanager
def engine(binary, profile, registry, dump, gate):
    quiet()
    port=settings(profile); env=environment(profile)
    # Even the ordinary negative engine is offered this env; it cannot enable the patch.
    env['NOPLAYOUT_M5_IDENTITY_REGISTRY']=str(registry)
    env.update(NOPLAYOUT_DUMP_PAINTS=str(dump), NOPLAYOUT_DUMP_CROP='0,0,512,32', NOPLAYOUT_DUMP_AFTER=str(gate))
    log_path=profile.parent/(profile.name+'.log')
    with log_path.open('xb') as log:
        child=subprocess.Popen([str(binary)],env=env,stdout=log,stderr=log,start_new_session=True)
        try:
            end=time.monotonic()+60
            while time.monotonic()<end:
                if child.poll() is not None: raise RuntimeError('owned engine exited before API startup; see its retained log')
                token_path=profile/'engine.token'
                if token_path.is_file():
                    client=Client(port,token_path.read_text().strip());client.profile=profile
                    try:
                        health=client.request('health','GET','/api/v1/health')
                        if health['engine']['pid']!=child.pid: raise RuntimeError('owned engine PID differs')
                        # Production mode intentionally publishes only the public port in
                        # engine.holder. Read the existing owned renderer URL log, then
                        # validate its private listener against this exact engine PID.
                        origins=set(re.findall(r'noplayout-renderer: program page (http://\S+)/host/renderer\.html\?',log_path.read_text(errors='replace')))
                        if not origins:time.sleep(.1);continue
                        if len(origins)!=1:raise RuntimeError('owned renderer origins disagree')
                        origin=urlsplit(origins.pop())
                        if origin.scheme!='http' or not ipaddress.ip_address(origin.hostname).is_loopback or origin.port is None:raise RuntimeError('owned renderer origin is not loopback HTTP')
                        internal_port=origin.port;internal=Client(internal_port,client.token)
                        if internal.request('internalHealth','GET','/api/v1/health')['engine']['pid']!=child.pid:raise RuntimeError('owned internal listener differs')
                        break
                    except (urllib.error.URLError,ValueError): pass
                time.sleep(.1)
            else: raise RuntimeError('owned engine API startup bound exceeded')
            env['NOPLAYOUT_UI_TOKEN']=client.token
            def ctl(*args):
                completed=subprocess.run([str(binary),'ctl','--port',str(internal_port),*map(str,args)],env=env,stdout=subprocess.PIPE,stderr=subprocess.PIPE,timeout=30)
                if completed.returncode: raise RuntimeError('owned ctl failed: '+completed.stderr.decode(errors='replace'))
                return json.loads(completed.stdout)
            yield client,ctl,internal.origin
        finally: stop(child)

def startup_controls(binary, out):
    controls=[]
    invalid=out/'invalid-registry.json';invalid.write_text('{"format":"wrong","documents":[]}')
    for name,registry in [('missing',None),('unreadable',out/'absent-registry.json'),('invalid',invalid)]:
        quiet()
        profile=out/('startup-'+name);port=settings(profile);env=environment(profile)
        if registry is not None: env['NOPLAYOUT_M5_IDENTITY_REGISTRY']=str(registry)
        with (out/('startup-'+name+'.log')).open('xb') as log:
            child=subprocess.Popen([str(binary)],env=env,stdout=log,stderr=log,start_new_session=True)
            try:
                code=child.wait(timeout=15)
                if code==0:raise RuntimeError('invalid registry did not fail engine startup')
            finally:stop(child)
        text=(out/('startup-'+name+'.log')).read_text()
        if 'identity registry' not in text and 'NOPLAYOUT_M5_IDENTITY_REGISTRY' not in text:raise RuntimeError('startup failure did not identify its registry cause')
        if registry is not None and str(registry) not in text:raise RuntimeError('startup failure omitted the registry path')
        controls.append(dict(name=name,exitCode=code))
    write(out/'startup-controls.json',controls)

def author(client,doc,out):
    out.mkdir();base='/api/v1/editor'
    created=client.request('documentCreate','POST',base+'/documents',dict(document=doc))
    assert created['id']==doc['id'] and created['revision']==0
    quiet()
    opened=client.request('previewStart','POST',base+'/preview/leases',dict(sourceKind='designed',documentId=doc['id'],documentRevision=0,requestId='start',editSequence=1,raster=doc['raster']))
    path=base+'/preview/leases/'+opened['leaseId']
    identity=dict(leaseId=opened['leaseId'],documentRevision=0,requestId='load',editSequence=1)
    viewer=None
    try:
        viewer=start_viewer(client,opened['leaseId'],out)
        client.request('previewLoad','POST',path+'/load',dict(identity,kind='load',document=doc))
        loaded=wait_loaded(client,path,identity)
        client.request('previewCapture','POST',path+'/capture',dict(identity,draftHash=loaded['draftHash'],requestId='capture-native',kind='capture',format='png',clean=True,segmentId=doc['segments'][0]['id'],timeMs=250))
        saved=client.request('documentSave','PUT',base+'/documents/'+doc['id'],doc,revision=0)
        assert saved['revision']==1
        job=client.request('exportPrepare','POST',base+'/documents/'+doc['id']+'/export',dict(documentRevision=1,requestId='export',allowFontFallback=False),revision=1)
        end=time.monotonic()+90
        while not job.get('artifact'):
            if 'fail' in job['checklist'].values():raise RuntimeError('production export checklist failed')
            if time.monotonic()>end:raise RuntimeError('production export bound exceeded')
            time.sleep(.1);job=client.request('exportState','GET',base+'/exports/'+job['jobId'])
        archive=client.request('artifactDownload','GET',job['artifact']['downloadUrl'])
        assert hashlib.sha256(archive).hexdigest()==job['artifact']['hash']
        (out/'export.zip').write_bytes(archive)
        with zipfile.ZipFile(io.BytesIO(archive)) as z:
            manifest=json.loads(z.read('manifest.ograf.json'))
            authored=json.loads(z.read('noplayout.designed.json'))
        assert authored['id']==doc['id'] and [s['id'] for s in authored['segments']]==[s['id'] for s in doc['segments']]
        write(out/'receipt.json',dict(evidence='real-edit-api',documentId=created['id'],revision=saved['revision'],manifest=manifest,operations=client.operations,exportSha256=job['artifact']['hash'],draftHash=loaded['draftHash']))
        return archive,manifest,authored
    finally:
        try:client.request('previewStop','POST',path+'/stop',dict(identity,kind='stop'))
        finally:stop_viewer(viewer)

def capture(binary,profile,registry,out,archive,manifest,positive):
    dump=out/'dump';gate=out/'capture-start'
    with engine(binary,profile,registry,dump,gate) as (client,ctl,internal_origin):
        zip_path=out/'package.zip';zip_path.write_bytes(archive)
        imported=ctl('import',zip_path)
        loaded=ctl('load','10',imported['manifestUrl'])
        assert loaded['result']['statusCode']==200
        url=internal_origin+'/host/renderer.html?__NOPLAYOUT_M5_IDENTITY=1'
        with urllib.request.urlopen(url,timeout=10) as response:html=response.read()
        assert (b'globalThis.__NOPLAYOUT_M5_IDENTITY=true' in html)==positive
        gate.touch()
        played=ctl('play','10','--goto','0')
        assert played['result']['statusCode']==200
        # Fix the judged dump window BEFORE requesting evidence, excluding teardown paints.
        indices=list(dump.rglob('fill.jsonl'))
        if len(indices)!=1:raise RuntimeError('expected exactly one owned output generation')
        complete=indices[0].read_bytes().rsplit(b'\n',1)[0]
        rows=[json.loads(line) for line in complete.splitlines()]
        if not rows:raise RuntimeError('owned output captured no complete frame records')
        samples=[];actions=[loaded['dispatched']['seq'],played['dispatched']['seq']]
        if positive:
            observed=ctl('custom','10','__m5_identity_samples','{}')
            assert observed['result']['statusCode']==200
            actions.append(observed['dispatched']['seq'])
            samples=observed['result']['payload']
        write(out/'observations.json',dict(manifest=manifest,samples=samples,actions=actions,positive=positive,index=str(indices[0].relative_to(out)),endK=rows[-1]['k']))
    return dict(directory=str(out),positive=positive)

def main():
    p=argparse.ArgumentParser();p.add_argument('--output',type=Path,required=True);args=p.parse_args()
    out=args.output;out.mkdir(parents=True,exist_ok=False)
    hook=Path(os.environ['NOPLAYOUT_TEST_HOOK_ENGINE']);ordinary=Path(os.environ['NOPLAYOUT_ORDINARY_ENGINE'])
    startup_controls(hook,out)
    doc=build_document('F1',None,[])
    for segment in doc['segments']:segment['id']='segment-'+uuid.uuid4().hex
    registry=out/'identity-registry.json'
    # Author through the real API; no hand-written package/module or fixture bytes.
    # The ordinary authoring engine ignores even this not-yet-existing registry path.
    with engine(ordinary,out/'author-profile',registry,out/'author-dump',out/'never-open') as (client,_ctl,_env):
        archive,manifest,authored=author(client,doc,out/'authoring')
    document_id=manifest['v_noplayout_designed']['documentId']
    assert document_id==authored['id']==doc['id']
    segments={s['id']:i+1 for i,s in enumerate(authored['segments'])}
    write(registry,dict(format='m5-identity-registry/1',documents=[dict(documentId=document_id,fixture=1,segments=segments)]))
    runs=[]
    unregistered=out/'unregistered-registry.json'
    write(unregistered,dict(format='m5-identity-registry/1',documents=[]))
    for name,binary,positive,binding,fixture in [('test-hook',hook,True,registry,1),('unregistered',hook,True,unregistered,0),('ordinary',ordinary,False,registry,None)]:
        case=out/name;case.mkdir()
        run=capture(binary,out/(name+'-profile'),binding,case,archive,manifest,positive)
        run['fixture']=fixture;runs.append(run)
    write(out/'native-inputs.json',dict(documentId=document_id,segments=segments,revision=manifest['v_noplayout_designed']['documentRevision'],runs=runs))

if __name__=='__main__':main()

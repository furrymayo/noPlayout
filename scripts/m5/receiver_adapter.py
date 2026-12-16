#!/usr/bin/env python3
"""Real-capture acceptance adapter. Lossless preflight is not NDI/four-plane qualification."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
import hashlib
import io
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
from capture_storage import DiskStop,SERIES_MIN_FREE,STEP_MIN_FREE,atomic_bytes,atomic_json,check_disk,compact_dump
from reference_setup import SetupStop,prepare_reference

ROOT=Path(__file__).resolve().parents[2]
# Harness-only K2g renderer-healthy no-paint bound (E-057/ADR0068), parent r17.
ENTRY_FIRST_PAINT_MAX_US=250000
ACQUISITION_RULE=dict(entry='first decodable matching fixture/revision/action/segment',entryMaxUs=ENTRY_FIRST_PAINT_MAX_US,interior='r18 first eligible: T-one nominal frame through T+250000us, strictly before next lower edge, within duration',interiorMaxLateUs=250000,endTarget='r17 one nominal frame within duration',frameReuse='entry/interior overlap only',comparison='actual decoded identity for every target',actionBinding='actual successful natural dispatch receipt',pairing='r19 same epoch/inc/paintSeq/paintedAt; same slot else nearest KEY, ties earlier',pairBoundSeconds=10)

class Control:
    def __init__(self,command,request,manifest_get=None):
        self.command=command;self.request=request;self._manifest_get=manifest_get
    def __call__(self,*args):return self.command(*args)
    def manifest(self,url):
        if self._manifest_get is None:raise ValueError('manifest reader missing')
        return self._manifest_get(url)

def _manifest_path(url):
    # Actual imports return an ordinary manifest.ograf.json basename. No URL
    # parsing/normalization is allowed to turn another spelling into that path.
    if not isinstance(url,str) or not re.fullmatch(r'/library/[0-9a-f]{64}/[A-Za-z0-9][A-Za-z0-9._-]*\.ograf\.json',url) or '..' in url:
        raise ValueError('imported manifest path refused')
    return url

class _NoManifestRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self,req,fp,code,msg,headers,newurl):
        # Raising here bypasses urllib's normal redirect-response cleanup.
        fp.close()
        raise ValueError('manifest redirect refused')

def _manifest_reader(origin,token,imported):
    """Read only successful imports on the already PID-validated internal origin."""
    bound=urlsplit(origin)
    if bound.scheme!='http' or not bound.hostname or not ipaddress.ip_address(bound.hostname).is_loopback or bound.port is None or bound.username is not None or bound.password is not None or bound.path or bound.query or bound.fragment:
        raise ValueError('manifest bound origin refused')
    opener=urllib.request.build_opener(urllib.request.ProxyHandler({}),_NoManifestRedirect())
    def read(url):
        path=_manifest_path(url)
        if path not in imported:raise ValueError('manifest URL was not successfully imported')
        target=origin+path
        request=urllib.request.Request(target,method='GET',headers={'x-noplayout-token':token})
        try:
            with opener.open(request,timeout=90) as response:
                if response.geturl()!=target:raise ValueError('manifest final URL differs')
                if not 200<=response.status<300:raise ValueError('manifest HTTP status refused')
                data=response.read(4*1024*1024+1)
        except urllib.error.HTTPError as error:
            # HTTPError is also a response; the failed open never enters `with`.
            error.close()
            raise ValueError('manifest HTTP read refused') from None
        except (urllib.error.URLError,OSError):
            raise ValueError('manifest HTTP read refused') from None
        if len(data)>4*1024*1024:raise ValueError('manifest response exceeds 4 MiB')
        value=json.loads(data)
        if not isinstance(value,dict):raise ValueError('manifest JSON object required')
        return value
    return read

def positive_document(fixture,receipt,archive):
    """R16: structural domain check on the exact receipt-bound export, never pixels."""
    from registry import entry_from_export,parse
    entry_from_export(fixture,receipt,archive)
    with zipfile.ZipFile(io.BytesIO(archive)) as exported:
        document=parse(exported.read('noplayout.designed.json'))
    if not isinstance(document.get('elements'),list):raise ValueError('identity positive requires exported elements')
    for element in document['elements']:
        properties=element.get('properties',{})
        if element.get('kind')=='clock' and properties.get('source')=='internal':
            if type(properties.get('running')) is not bool:raise ValueError('identity positive requires boolean internal clock base running')
            if properties['running']:raise ValueError('identity positive refused: base-running internal clock '+element['id']+' carries load history outside the identity key')
    return document


def positive_entry(receipt):
    if not isinstance(receipt,dict) or receipt.get('entryMode')!='natural':
        raise ValueError('judge positive requires an actual natural entry receipt; explicitCut/missing refused')
    request=receipt.get('request',{});command=request.get('command',{});response=receipt.get('response',{})
    dispatch=response.get('dispatched',{});result=response.get('result',{});seq=dispatch.get('seq')
    if request.get('op')!='command' or command.get('cmd') not in ('play','stop') or command.get('skipAnimation') is not False or result.get('statusCode')!=200 or type(seq) is not int or not 0<=seq<=0xffffffff or result.get('seq')!=seq:
        raise ValueError('natural entry receipt must contain the real successful non-cut request/dispatch/result; refusal is not a positive')
    return 'natural'

def sample_eligible(patch,fixture,revision,segment,target,duration,rate_num,rate_den,action=None):
    """R17 legacy/end-target predicate retained unchanged for prior controls."""
    if not 0<=target<=duration or rate_num<=0 or rate_den<=0:raise ValueError('target outside declared segment/rate')
    time_us=patch['timeUs']
    return (patch['fixture'],patch['revision'],patch['segment'])==(fixture,revision,segment) and (action is None or patch['action']==action) and 0<=time_us<=duration and (time_us<=ENTRY_FIRST_PAINT_MAX_US if target==0 else abs(time_us-target)*rate_num<=1000000*rate_den)

def comparison_target_us(sample):
    """R17 comparison control; new positives use comparison_identity_us."""
    return sample['decoded']['timeUs'] if sample['targetUs']==0 else sample['targetUs']

def acquisition_eligible(patch,fixture,revision,segment,target,duration,rate_num,rate_den,action=None,next_target=None):
    if not 0<=target<=duration or rate_num<=0 or rate_den<=0:raise ValueError('target outside declared segment/rate')
    if next_target is not None and not target<next_target<=duration:raise ValueError('next frozen target must strictly increase within duration')
    if target in (0,duration):return sample_eligible(patch,fixture,revision,segment,target,duration,rate_num,rate_den,action=action)
    time_us=patch['timeUs']
    matches=(patch['fixture'],patch['revision'],patch['segment'])==(fixture,revision,segment) and (action is None or patch['action']==action)
    lower=time_us>=target or (target-time_us)*rate_num<=1000000*rate_den
    before_next=next_target is None or (next_target-time_us)*rate_num>1000000*rate_den
    return matches and 0<=time_us<=duration and lower and time_us<=target+250000 and before_next

def comparison_identity_us(sample):
    return sample['decoded']['timeUs']

def record_phase_cadence(case,plan):
    from cadence import identity_cadence
    try:
        sender=json.loads((case/'sender-receipt.json').read_text());positive_entry(sender)
        identity=dict(fixture=plan['fixture'],revision=plan['revision'],segment=plan['segment'],action=sender['response']['dispatched']['seq'])
        rows=[json.loads(line) for line in (case/'selection-trace.jsonl').read_text().splitlines()]
        result=identity_cadence(rows,identity)
    except (OSError,ValueError,KeyError,TypeError) as error:
        result=dict(status='UNAVAILABLE',reason=str(error),gate=False,causeAttributed=False)
    write(case/'cadence.json',result)
    return result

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
    base=ROOT/'work/profiles' if ROOT==Path('/Users')/'Shared'/'noplayout-kit-m5' else Path(os.environ['TMPDIR'])
    return base/('pair-'+uuid.uuid4().hex+'-'+fixture)

def write(path,value):atomic_json(path,value)

def quiet():
    # The installed operator kit is M2-only. Source/Studio executions still
    # require the explicit waiter, including every worker evidence stage.
    if ROOT==Path('/Users')/'Shared'/'noplayout-kit-m5' and not os.environ.get('NOPLAYOUT_M5_QUIET_WINDOW'):return
    from evidence import quiet as wait
    wait()

def capture_environment(env,registry,out,identity_enabled=True,dumping=True):
    env=dict(env)
    for key in ('NOPLAYOUT_M5_IDENTITY_REGISTRY','NOPLAYOUT_M5_TEST_HOOKS','__NOPLAYOUT_M5_IDENTITY'):env.pop(key,None)
    for key in ('NOPLAYOUT_DUMP_PAINTS','NOPLAYOUT_DUMP_CROP','NOPLAYOUT_DUMP_AFTER','NOPLAYOUT_DUMP_FRAMES'):env.pop(key,None)
    if dumping:env.update(NOPLAYOUT_DUMP_PAINTS=str(out/'dump'),NOPLAYOUT_DUMP_CROP='0,0,1920,1080',NOPLAYOUT_DUMP_AFTER=str(out/'capture-start'))
    if identity_enabled:env.update(NOPLAYOUT_M5_IDENTITY_REGISTRY=str(registry),NOPLAYOUT_M5_TEST_HOOKS='1',__NOPLAYOUT_M5_IDENTITY='1')
    return env

@contextmanager
def engine(binary,profile,registry,out,seed,identity_enabled=True,dumping=True,ndi_source=None,bundle=None):
    from identity_native import environment,settings,stop
    from api_author import Client
    quiet();port=settings(profile);env=environment(profile)
    if bundle is None and ROOT==Path('/Users')/'Shared'/'noplayout-kit-m5':bundle=ROOT
    if ndi_source is not None:
        if not ndi_source.startswith('NOPLAYOUT M5 '):raise ValueError('refusing unowned NDI source name')
        configured=json.loads((profile/'settings.json').read_text())
        configured['channels'][0]['ndi']=dict(enabled=True,sourceName=ndi_source,mode='separate',fillType='unshaped')
        write(profile/'settings.json',configured)
    if bundle is not None:
        env.update(NOPLAYOUT_HOST_DIR=str(bundle/'bin/host'),NOPLAYOUT_RENDERER=str(bundle/'bin/noplayout-renderer.app/Contents/MacOS/noplayout-renderer'),NOPLAYOUT_OUTPUT=str(bundle/'bin/noplayout-output'))
    (profile/'editor').mkdir();shutil.copytree(seed,profile/'editor/designed')
    env=capture_environment(env,registry,out,identity_enabled,dumping=dumping)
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
            imported_manifests=set()
            manifest_get=_manifest_reader(origin.scheme+'://'+origin.netloc,client.token,imported_manifests)
            def ctl(*args):
                result=subprocess.run([str(binary),'ctl','--port',str(origin.port),*map(str,args)],env=env,capture_output=True,timeout=30)
                if result.returncode:raise ValueError('owned playout API command failed; no token or raw response logged')
                response=json.loads(result.stdout)
                if args and args[0]=='import' and isinstance(response,dict):
                    url=response.get('manifestUrl');digest=response.get('contentHash')
                    try:path=_manifest_path(url)
                    except ValueError:pass # The reader refuses malformed import URLs.
                    else:
                        if isinstance(digest,str) and re.fullmatch('[0-9a-f]{64}',digest) and path.split('/')[2]==digest:
                            imported_manifests.add(path)
                return response
            # Same authenticated real /ctl route, using Client's existing 90s HTTP
            # bound instead of the CLI's 20s bound for a real 65s natural play.
            yield client,Control(ctl,lambda body:internal.request('naturalPlay','POST','/api/v1/internal/ctl',body),manifest_get)
        finally:
            try:stop(child)
            finally:
                from receiver_coverage import record
                if dumping:record(out)

def bridge(case,mode,executable=None):
    if mode not in ('pair','decode','select'):raise ValueError('unsupported capture bridge mode; four-plane qualification is a separate lane')
    if mode=='pair':
        source=json.loads((case/'positive-source.json').read_text())
        positive_document(source['fixture'],source['receipt'],(case/'export.zip').read_bytes())
    quiet();env=dict(os.environ,NOPLAYOUT_M5_PAIR_DIR=str(case),NOPLAYOUT_M5_PAIR_MODE=mode)
    log=case/(mode+'-judge.log')
    with log.open('xb') as stream:
        command=[str(executable),'native_capture_receipt_pair','--exact','--ignored','--nocapture'] if executable else ['cargo','test','--locked','-p','noplayout-oracle','--test','m5_capture_pair','native_capture_receipt_pair','--','--exact','--ignored','--nocapture']
        result=subprocess.run(command,cwd=ROOT,env=env,stdout=stream,stderr=subprocess.STDOUT)
    text=log.read_text();rows=re.findall(r'M5_CAPTURE_JSON (\{[^\n]+\})',text)
    if len(rows)!=1:raise ValueError('native capture bridge failed; original log retained')
    value=json.loads(rows[0]);value['processExitCode']=result.returncode
    return value

def paired_dump(out):
    """Legacy r12 diagnostic only. Natural positives use ordered natural_samples."""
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

def editor_capture(client,out,manifest,segment,time_us,data=None):
    check_disk(out,STEP_MIN_FREE)
    from api_author import start_viewer,stop_viewer,wait_loaded
    marker=manifest['v_noplayout_designed'];base='/api/v1/editor'
    saved=client.request('editorDocument','GET',base+'/documents/'+marker['documentId'])
    if saved['revision']!=marker['documentRevision']:raise ValueError('saved editor revision differs')
    document=saved['document'];quiet()
    opened=client.request('editorStart','POST',base+'/preview/leases',dict(sourceKind='designed',documentId=document['id'],documentRevision=saved['revision'],requestId='start',editSequence=1,raster=document['raster']))
    path=base+'/preview/leases/'+opened['leaseId'];identity=dict(leaseId=opened['leaseId'],documentRevision=saved['revision'],requestId='load',editSequence=1)
    viewer=None
    try:
        viewer=start_viewer(client,opened['leaseId'],out)
        client.request('editorLoad','POST',path+'/load',dict(identity,kind='load',document=document))
        loaded=wait_loaded(client,path,identity)
        if data:
            request=dict(identity,draftHash=loaded['draftHash'],kind='setData',data=data)
            response=client.request('editorData','POST',path+'/data',request)
            write(out/'editor-data-receipt.json',dict(request=request,response=response))
        receipt=client.request('captureAtDecodedTime','POST',path+'/capture',dict(identity,draftHash=loaded['draftHash'],requestId='capture',kind='capture',format='png',clean=True,segmentId=segment,timeMs=time_us/1000))
        png=client.request('captureArtifact','GET',receipt['downloadUrl'])
        action=capture_action(receipt,png)
        atomic_bytes(out/'editor.png',png);write(out/'editor-receipt.json',receipt)
        return action
    finally:
        try:client.request('editorStop','POST',path+'/stop',dict(identity,kind='stop'))
        finally:stop_viewer(viewer)

def author_all(out):
    import api_author
    original=api_author.engine;request=api_author.Client.request;run=subprocess.run;seeds=[]
    @contextmanager
    def recorded(*args):
        quiet()
        with original(*args) as client:
            if args[1].name=='author':seeds.append(client.profile/'editor/designed')
            yield client
    def gated_request(client,op,*args,**kwargs):
        if op=='previewStart':quiet()
        return request(client,op,*args,**kwargs)
    def gated_run(argv,*args,**kwargs):
        if argv[0]=='node':quiet()
        return run(argv,*args,**kwargs)
    with patch.object(api_author,'engine',recorded),patch.object(api_author.Client,'request',gated_request),patch.object(subprocess,'run',gated_run),patch.object(sys,'argv',['api_author.py','--output',str(out)]):
        if api_author.main()!=0:raise ValueError('real authoring failed; retained')
    if len(seeds)!=1:raise ValueError('owned authoring document seed unknown')
    return seeds[0]

def build_bridge(out):
    if ROOT==Path('/Users')/'Shared'/'noplayout-kit-m5':
        executable=ROOT/'bin/tests/m5_capture_pair'
        if executable.is_symlink() or not executable.is_file():raise ValueError('packaged lossless bridge missing')
        return executable
    quiet()
    result=subprocess.run(['cargo','test','--locked','-p','noplayout-oracle','--test','m5_capture_pair','--no-run','--message-format=json'],cwd=ROOT,capture_output=True,text=True)
    (out/'bridge-build.log').write_text(result.stdout+result.stderr)
    if result.returncode:raise ValueError('capture bridge build failed')
    artifacts=[json.loads(line) for line in result.stdout.splitlines() if line.startswith('{')]
    paths={row['executable'] for row in artifacts if row.get('reason')=='compiler-artifact' and row.get('target',{}).get('name')=='m5_capture_pair' and row.get('executable')}
    if len(paths)!=1:raise ValueError('capture bridge executable is not uniquely identified')
    return Path(paths.pop())

def natural_samples(case,ctl,executable,plan,before_play=None,entry_request=None):
    indices=list((case/'dump').rglob('fill.jsonl'))
    if len(indices)!=1:raise ValueError('owned output index not unique')
    plan=dict(plan,index=str(indices[0].relative_to(case)),acquisition=ACQUISITION_RULE)
    write(case/'selector.json',plan) # frozen BEFORE opening capture or natural entry
    request=entry_request if entry_request is not None else dict(op='command',channel='1',command=dict(cmd='play',target=dict(layer=10),goto=0,skipAnimation=False))
    write(case/'sender-intent.json',dict(entryMode='natural',request=request))
    quiet();env=dict(os.environ,NOPLAYOUT_M5_PAIR_DIR=str(case),NOPLAYOUT_M5_PAIR_MODE='select')
    process=subprocess.Popen([str(executable),'native_capture_receipt_pair','--exact','--ignored','--nocapture'],env=env,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True)
    gate=case/'capture-start';prefix=''
    try:
        if process.stdout is None:raise ValueError('selector has no output')
        for line in process.stdout:
            prefix+=line
            if line.strip()=='M5_SELECTOR_READY':break
        else:raise ValueError('selector did not become ready; original log retained')
        gate.touch()
        # The selector is already running/ready before load. Do not spend a new
        # blocking quiet wait after starting real-time clocks in the graphic.
        if before_play is not None:before_play()
        def dispatch():
            played=ctl.request(request)
            sender=dict(entryMode='natural',request=request,response=played)
            temporary=case/'sender-receipt.pending.json';target=case/'sender-receipt.json'
            if target.exists():raise ValueError('natural sender receipt already exists; no overwrite or re-sample')
            write(temporary,sender);temporary.rename(target)
            return played
        with ThreadPoolExecutor(max_workers=1) as pool:
            pending=pool.submit(dispatch)
            try:
                tail,_=process.communicate(timeout=90)
                (case/'selection-judge.log').write_text(prefix+tail)
            finally:gate.unlink(missing_ok=True)
            played=pending.result()
        sender=dict(entryMode='natural',request=request,response=played)
        first=json.loads((case/'first-paint.json').read_text()) if (case/'first-paint.json').exists() else None
        write(case/'entry-receipt.json',dict(sender,firstPaintOffsetUs=first['firstPaintOffsetUs'] if first else None,firstPaint=first,acquisition=ACQUISITION_RULE))
        positive_entry(sender)
        if played['result']['statusCode']!=200:raise ValueError('real natural action refused; no inferred sender receipt')
        if process.returncode:raise ValueError('first natural sampling failed; no re-sample; original trace/frames retained')
        return played,json.loads((case/'selection.json').read_text())
    finally:
        gate.unlink(missing_ok=True)
        if process.poll() is None:process.kill();process.wait()
        if not (case/'selection-judge.log').exists():(case/'selection-judge.log').write_text(prefix)

def natural_request(step=None):
    command=dict(cmd='stop' if step is None else 'play',target=dict(layer=10),skipAnimation=False)
    if step is not None:command['goto']=step
    return dict(op='command',channel='1',command=command)

def phase_plans(fixture,document):
    phases=[]
    for index,segment in enumerate(document['segments'] if fixture=='F6' else document['segments'][:1]):
        targets=[0,250000,500000,750000,1000000] if fixture=='F6' else [0,10000000,65000000] if fixture=='F4' else [target_us(segment['durationMs'])]
        duration=target_us(segment['durationMs'])
        if any(t>duration for t in targets):raise ValueError('fixed target outside authored segment')
        phases.append(dict(segmentId=segment['id'],durationUs=duration,targets=targets,priorSteps=list(range(index)),request=natural_request(None if segment['kind']=='out' else index)))
    return phases

def preflight(authored,seed,hook,out,fixtures):
    try:
        disk=check_disk(out,SERIES_MIN_FREE)
        return _preflight(authored,seed,hook,out,fixtures,disk)
    except DiskStop as error:
        write(out/'infra-stop.json',error.details)
        raise
    except SetupStop as error:
        write(out/'harness-setup-stop.json',error.details)
        raise

def _preflight(authored,seed,hook,out,fixtures,disk):
    registry=authored/'identity-registry.json';binding=json.loads(registry.read_text());results=[];prepared=[]
    for fixture in fixtures:
        receipt=json.loads((authored/fixture/'receipt.json').read_text());archive=(authored/fixture/'export.zip').read_bytes()
        doc=positive_document(fixture,receipt,archive)
        entry=next(r for r in binding['documents'] if r['documentId']==receipt['documentId'])
        if entry!=receipt['identityRegistryEntry']:raise ValueError('registry differs from exact export receipt')
        prepared.append((fixture,receipt,archive,doc,entry,phase_plans(fixture,doc)))
    # Freeze every fixture/phase/target before building or starting any capture.
    write(out/'series-plan.json',dict(entryMode='natural',acquisition=ACQUISITION_RULE,storage=dict(seriesMinimumBytes=SERIES_MIN_FREE,stepMinimumBytes=STEP_MIN_FREE,preflight=disk,lifecycle='close dumping source and verify compaction before separate non-dumping editor references'),registrySha256=hashlib.sha256(registry.read_bytes()).hexdigest(),fixtures=[dict(fixture=f,documentId=r['documentId'],revision=r['revision'],phases=p) for f,r,a,d,e,p in prepared]))
    executable=build_bridge(out)
    for fixture,receipt,archive,doc,entry,phases in prepared:
        check_disk(out,STEP_MIN_FREE)
        folder=out/fixture;folder.mkdir();rate=doc['raster']['frameRate'];manifest=receipt['manifest']
        for phase in phases:
            case=folder/phase['segmentId'];case.mkdir()
            plan=dict(fixture=entry['fixture'],revision=receipt['revision'],segment=entry['segments'][phase['segmentId']],durationUs=phase['durationUs'],targets=phase['targets'],rateNum=rate['numerator'],rateDen=rate['denominator'])
            check_disk(out,STEP_MIN_FREE)
            # The start trigger is latched. Only closing this owned source stops
            # raw production; unlinking the trigger is not a stop operation.
            try:
                with engine(hook,profile_path(fixture),registry,case,seed) as (program_client,ctl):
                    imported=ctl('import',authored/fixture/'export.zip')
                    write(case/'program-import-receipt.json',imported)
                    def load():
                        loaded=ctl('load','10',imported['manifestUrl']);write(case/'load-receipt.json',loaded)
                        if loaded['result']['statusCode']!=200:raise ValueError('real load refused')
                        for step in phase['priorSteps']:
                            request=natural_request(step);response=ctl.request(request)
                            prior=dict(entryMode='natural',request=request,response=response);write(case/('prior-'+str(step)+'.json'),prior);positive_entry(prior)
                    try:played,samples=natural_samples(case,ctl,executable,plan,before_play=load,entry_request=phase['request'])
                    finally:
                        if fixture=='F6':record_phase_cadence(case,plan)
            finally:
                if (case/'dump').is_dir():
                    quiet()
                    write(case/'storage-receipt.json',compact_dump(case/'dump'))
            reference_source=case/'reference-source';reference_source.mkdir()
            check_disk(out,STEP_MIN_FREE)
            with engine(hook,profile_path(fixture),registry,reference_source,seed,dumping=False) as (client,reference_ctl):
                prepare_reference(client,reference_ctl,authored/fixture/'export.zip',receipt,imported,reference_source)
                for sample in samples:
                    check_disk(out,STEP_MIN_FREE)
                    destination=case/sample['directory'];observed=sample['decoded']
                    write(destination/'sender-receipt.json',json.loads((case/'entry-receipt.json').read_text()))
                    atomic_bytes(destination/'export.zip',archive);write(destination/'positive-source.json',dict(fixture=fixture,receipt=receipt))
                    expected=dict(fixture=entry['fixture'],revision=receipt['revision'],action=played['dispatched']['seq'],segment=entry['segments'][phase['segmentId']],timeUs=observed['timeUs'])
                    if not acquisition_eligible(observed,entry['fixture'],receipt['revision'],entry['segments'][phase['segmentId']],sample['targetUs'],plan['durationUs'],plan['rateNum'],plan['rateDen'],action=played['dispatched']['seq'],next_target=sample['nextTargetUs']):raise ValueError('selected frame outside frozen coverage')
                    action=editor_capture(client,destination,manifest,phase['segmentId'],observed['timeUs'])
                    target=comparison_identity_us(sample)
                    write(destination/'acquisition-receipt.json',dict(declaredTargetUs=sample['targetUs'],actualTimeUs=observed['timeUs'],offsetUs=observed['timeUs']-sample['targetUs'],comparisonTargetUs=target,nextTargetUs=sample['nextTargetUs'],decoded=observed,firstPaintOffsetUs=sample['firstPaintOffsetUs'],acquisition=ACQUISITION_RULE))
                    write(destination/'sample.json',dict(expected=expected,expectedEditorAction=action,targetUs=target,rateNum=plan['rateNum'],rateDen=plan['rateDen']))
                    value=bridge(destination,'pair',executable);results.append(dict(fixture=fixture,segment=phase['segmentId'],targetUs=sample['targetUs'],comparisonTargetUs=target,firstPaintOffsetUs=sample['firstPaintOffsetUs'],**value));write(out/'preflight.json',results)
                    if value['verdict']!='PASS':raise ValueError('actual natural lossless comparison failed; STOP; first sample retained, no re-sample')
    return results

def main():
    p=argparse.ArgumentParser();p.add_argument('--output',type=Path,required=True);p.add_argument('--hook',type=Path,required=True);p.add_argument('--fixtures',default='F1,F4');a=p.parse_args()
    out=a.output;out.mkdir(parents=True,exist_ok=False)
    seed=author_all(out/'authored')
    cases=out/'lossless';cases.mkdir()
    result=preflight(out/'authored',seed,a.hook,cases,a.fixtures.split(','))
    print(json.dumps(dict(evidence='lossless preflight only',results=result)))
if __name__=='__main__':main()

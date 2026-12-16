#!/usr/bin/env python3
"""Owned M5 NDI front lane: runtime, one real four-plane positive, oraclePassed.
No ordinary frame-oracle picture substitutes for a Designed capture. No runtime override.
"""
from contextlib import contextmanager
import hashlib,json,os,shutil,subprocess,time,uuid,zipfile
from pathlib import Path
from typing import Any
from capture_storage import atomic_json,check_disk,SERIES_MIN_FREE,STEP_MIN_FREE,compact_dump

ENTRY='m5_ndi_transport_entry'

def transport(executable,out,mode,**fields):
    if mode in ('receive','reference') and (not isinstance(fields.get('source'),str) or not fields['source'].startswith('NOPLAYOUT M5 ')):
        raise ValueError('refusing unowned NDI source before network activity')
    out.mkdir(parents=True,exist_ok=False)
    plan=dict(mode=mode,out=str(out),**fields);atomic_json(out/'plan.json',plan)
    env=dict(os.environ,NOPLAYOUT_M5_NDI_PLAN=str(out/'plan.json'))
    log=(out/'transport.log').open('xb')
    child=subprocess.Popen([str(executable),ENTRY,'--exact','--ignored','--nocapture'],env=env,stdout=log,stderr=subprocess.STDOUT,start_new_session=True)
    return child,log

def finish(child,log,stop=None):
    if stop is not None:stop.touch(exist_ok=False)
    try:
        try:code=child.wait(timeout=15)
        except subprocess.TimeoutExpired:
            from identity_native import stop as terminate
            terminate(child);raise ValueError('owned NDI transport did not close; original log retained')
        if code:raise ValueError('owned NDI transport failed; original log retained')
    finally:log.close()

def wait_ready(child,out):
    end=time.monotonic()+30
    while time.monotonic()<end:
        if (out/'ready.json').is_file():return
        if child.poll() is not None:raise ValueError('NDI transport exited before ready; original log retained')
        time.sleep(.05)
    raise ValueError('NDI transport readiness bound exceeded')

@contextmanager
def owned_transport(executable,out,mode,**fields):
    stop=out.parent/(out.name+'-stop')
    child,log=transport(executable,out,mode,stop=str(stop),**fields)
    try:
        wait_ready(child,out);yield child
    finally:finish(child,log,stop)

def runtime_probe(executable,out):
    child,log=transport(executable,out,'probe');finish(child,log)
    receipt=json.loads((out/'runtime.json').read_text())
    if receipt['verdict']=='NDI_RUNTIME_AVAILABLE':print('NDI runtime found: '+receipt['runtimePath'],flush=True)
    else:
        print('NDI runtime not available. Searched:',flush=True)
        for path in receipt.get('searched',[]):print('  '+path,flush=True)
    return receipt

def front_rows(probe,studio) -> dict[str,Any]:
    if probe['verdict']=='NDI_RUNTIME_ABSENT':
        status='NDI_RUNTIME_ABSENT_STUDIO' if studio else 'STOP'
        return {name:dict(status=status,qualification=False,reason='real runtime probe absent; no sender/receiver attempted',probe=probe) for name in ('runtime','fourPlanePositive','oraclePassed')}
    if probe['verdict']!='NDI_RUNTIME_AVAILABLE':raise ValueError('invalid runtime probe verdict')
    return dict(runtime=dict(status='PASS',qualification=False,probe=probe))

def native_prepare(pair_executable,sample):
    env=dict(os.environ,NOPLAYOUT_M5_PAIR_DIR=str(sample),NOPLAYOUT_M5_PAIR_MODE='prepare')
    with (sample/'prepare.log').open('xb') as log:
        code=subprocess.call([str(pair_executable),'native_capture_receipt_pair','--exact','--ignored','--nocapture'],env=env,stdout=log,stderr=subprocess.STDOUT)
    if code:raise ValueError('native lossless normalization failed; no NDI verdict inferred')

def normalize(executable,capture,out,expected):
    child,log=transport(executable,out,'normalize',capture=str(capture),expected=expected);finish(child,log)
    receipt=json.loads((out/'result.json').read_text())
    if receipt['verdict']!='PREPARED_NOT_JUDGED':raise ValueError('NDI normalization not completed')
    return out/'normalized.bgra'

def consume_oracle(root,out,source,report):
    from observer import Sampler
    # Exercise the existing receiver gate, NOT a forged health/process sample.
    # This one front-lane report never qualifies the continuous co-load observer.
    run_id=uuid.uuid4().hex
    passed=report.get('verdict')=='PASS' and report.get('lossless',{}).get('identityMatches') is True and report.get('ndi',{}).get('ndiVerdict')=='PASS'
    directory=out/'receiver';directory.mkdir()
    atomic_json(directory/'baseline.json',dict(runId=run_id,phase='baseline',writtenUnixMs=int(time.time()*1000),sources=[dict(source=source,rateNum=60000,rateDen=1001,report={'pass':passed})]))
    sampler=Sampler.__new__(Sampler);sampler.kit=root.resolve();sampler.output=out.resolve();sampler.run_id=run_id
    actual=sampler.receiver('baseline',{source},(60000,1001))
    return dict(oraclePassed=actual,scope='existing receiver gate consumption only; not continuous co-load/health qualification',judgeVerdict=report.get('verdict'))

def curate_seed(authored,seed,destination,fixtures):
    """Only byte-identical saved document records, never tokens/settings/backups."""
    destination.mkdir(parents=True,exist_ok=False);receipts=[]
    for fixture in fixtures:
        certificate=json.loads((authored/fixture/'receipt.json').read_text())
        archive=authored/fixture/'export.zip'
        if hashlib.sha256(archive.read_bytes()).hexdigest()!=certificate['exportSha256']:raise ValueError('seed ZIP differs from certified archive')
        key=hashlib.sha256(certificate['documentId'].encode()).hexdigest();path=seed/key/'document.json'
        if path.is_symlink() or path.parent.is_symlink() or not path.is_file() or path.stat().st_size>4*1024*1024:raise ValueError('unsafe saved document seed')
        raw=path.read_bytes();record=json.loads(raw);resource=record['resource'];publication=record['publication']
        with zipfile.ZipFile(archive) as exported:document=json.loads(exported.read('noplayout.designed.json'))
        if record['formatVersion']!=1 or record['deleted'] is not False or resource['id']!=certificate['documentId'] or resource['revision']!=certificate['revision'] or resource['document']!=document or publication['documentId']!=resource['id'] or publication['documentRevision']!=resource['revision']:raise ValueError('saved document seed differs from exact certified publication')
        target=destination/key;target.mkdir();(target/'document.json').write_bytes(raw)
        receipts.append(dict(fixture=fixture,documentId=resource['id'],revision=resource['revision'],recordSha256=hashlib.sha256(raw).hexdigest()))
    return receipts

def positive(root,out,authored,seed,hook,pair_executable,ndi_executable,bundle=None):
    from receiver_adapter import engine,profile_path,positive_document,natural_samples,natural_request,editor_capture,bridge,quiet
    from reference_setup import prepare_reference
    check_disk(out,SERIES_MIN_FREE)
    fixture='F1';cert=json.loads((authored/fixture/'receipt.json').read_text());archive=authored/fixture/'export.zip'
    document=positive_document(fixture,cert,archive.read_bytes());entry=cert['identityRegistryEntry'];registry=authored/'identity-registry.json'
    segment=document['segments'][0];duration=int(segment['durationMs']*1000)
    plan=dict(fixture=entry['fixture'],revision=cert['revision'],segment=entry['segments'][segment['id']],durationUs=duration,targets=[duration],rateNum=60000,rateDen=1001)
    atomic_json(out/'frozen-plan.json',dict(qualification=False,scope='front-lane positive only; not long-series qualification',plan=plan,exportSha256=cert['exportSha256']))
    case=out/'program';case.mkdir();source='NOPLAYOUT M5 '+uuid.uuid4().hex
    try:
        with engine(hook,profile_path(fixture),registry,case,seed,ndi_source=source,bundle=bundle) as (_,ctl):
            imported=ctl('import',archive);atomic_json(case/'program-import-receipt.json',imported)
            quiet()
            with owned_transport(ndi_executable,out/'program-receiver','receive',source=source,programSelection=str(case/'selection.json'),**plan) as receiver:
                def load():
                    result=ctl('load','10',imported['manifestUrl']);atomic_json(case/'load-receipt.json',result)
                    if result['result']['statusCode']!=200:raise ValueError('NDI front source load refused')
                played,samples=natural_samples(case,ctl,pair_executable,plan,before_play=load,entry_request=natural_request(0))
                from ndi_matrix import wait_candidates
                wait_candidates(receiver,out/'program-receiver',samples)
    finally:
        if (case/'dump').is_dir():
            quiet();storage=compact_dump(case/'dump');atomic_json(case/'storage-receipt.json',storage)
            if storage.get('verdict')!='PASS' or storage.get('verified') is not True or storage.get('rawRemoved') is not True:raise ValueError('front closed dump compaction not verified')
    if len(samples)!=1:raise ValueError('front lane did not retain exactly one declared program pair')
    selected=samples[0];sample=case/selected['directory'];observed=selected['decoded']
    atomic_json(sample/'sender-receipt.json',json.loads((case/'entry-receipt.json').read_text()))
    shutil.copy2(archive,sample/'export.zip');atomic_json(sample/'positive-source.json',dict(fixture=fixture,receipt=cert))
    expected=dict(fixture=entry['fixture'],revision=cert['revision'],action=played['dispatched']['seq'],segment=plan['segment'],timeUs=observed['timeUs'])
    reference=out/'editor-source';reference.mkdir();check_disk(out,STEP_MIN_FREE)
    with engine(hook,profile_path(fixture),registry,reference,seed,dumping=False,bundle=bundle) as (client,ctl):
        prepare_reference(client,ctl,archive,cert,imported,reference)
        action=editor_capture(client,sample,cert['manifest'],segment['id'],observed['timeUs'])
    atomic_json(sample/'sample.json',dict(expected=expected,expectedEditorAction=action,targetUs=observed['timeUs'],rateNum=60000,rateDen=1001))
    pair=bridge(sample,'pair',pair_executable)
    if pair['verdict']!='PASS':raise ValueError('front lane lossless prerequisite failed; no NDI positive')
    native_prepare(pair_executable,sample)
    ndi_pixels=normalize(ndi_executable,out/'program-receiver',out/'program-normalized',expected)
    check_disk(out,STEP_MIN_FREE);quiet();reference_source='NOPLAYOUT M5 '+uuid.uuid4().hex;go=out/'reference-go'
    with owned_transport(ndi_executable,out/'reference-sender','reference',source=reference_source,go=str(go),programFill=str(sample/'program.fill'),programKey=str(sample/'program.key')):
        with owned_transport(ndi_executable,out/'reference-receiver','receive',source=reference_source,fixture=entry['fixture'],revision=cert['revision'],segment=plan['segment'],exactTimeUs=expected['timeUs']):
            go.touch(exist_ok=False);deadline=time.monotonic()+10
            while time.monotonic()<deadline:
                index=out/'reference-receiver/frames.jsonl'
                if index.is_file():
                    rows=[json.loads(line) for line in index.read_text().splitlines() if line]
                    if any(f['plane']=='FILL' and k['plane']=='KEY' and f['timecode']==k['timecode'] for f in rows for k in rows):break
                time.sleep(.05)
            else:raise ValueError('plain reference did not produce an exact-timecode pair within the existing acquisition bound')
    ref_pixels=normalize(ndi_executable,out/'reference-receiver',out/'reference-normalized',expected)
    judge=out/'four-plane';judge.mkdir()
    for name,path in [('editor',sample/'editor.bgra'),('program',sample/'program.bgra'),('ndi',ndi_pixels),('reference',ref_pixels)]:shutil.copy2(path,judge/(name+'.bgra'))
    atomic_json(judge/'sample.json',dict(width=1920,height=1080,rateNum=60000,rateDen=1001,targetUs=observed['timeUs'],expected=expected,expectedEditorAction=action,encoding='premultiplied-bgra8',**{n:n+'.bgra' for n in ('editor','program','ndi','reference')}))
    quiet();process=subprocess.run([str(root/'bin/m5-judge' if bundle else root/'target/release/m5-judge'),str(judge)],capture_output=True,text=True)
    (judge/'judge.log').write_text(process.stdout+process.stderr)
    report=json.loads(process.stdout);atomic_json(judge/'result.json',report)
    if process.returncode or report['verdict']!='PASS':raise ValueError('actual four-plane judge refused; original result retained')
    oracle=consume_oracle(out,out,source,report)
    oracle['judgeSha256']=hashlib.sha256((judge/'result.json').read_bytes()).hexdigest()
    atomic_json(out/'oracle.json',oracle)
    if not oracle['oraclePassed']:raise ValueError('four-plane oraclePassed refused')
    return dict(fourPlanePositive=dict(status='PASS',qualification=False,reason='front-lane F1 only; not long-series qualification',judge=report),oraclePassed=dict(status='PASS',qualification=False,proof=oracle))

def run_front(root,out,authored,seed,hook,pair_executable,ndi_executable,studio=False,bundle=None):
    out.mkdir(parents=True,exist_ok=False)
    rows=front_rows(runtime_probe(ndi_executable,out/'runtime-probe'),studio)
    if rows['runtime']['status']!='PASS':atomic_json(out/'result.json',dict(rows=rows,qualification=False));return rows
    try:rows.update(positive(root,out,authored,seed,hook,pair_executable,ndi_executable,bundle))
    except (ValueError,OSError,RuntimeError,subprocess.SubprocessError) as error:
        rows.update({name:dict(status='STOP',qualification=False,reason=str(error)) for name in ('fourPlanePositive','oraclePassed')})
    atomic_json(out/'result.json',dict(rows=rows,qualification=False));return rows

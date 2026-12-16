#!/usr/bin/env python3
"""Exact-head software receipts, separate from physical M2 acceptance. No inferred passes."""
import argparse
import hashlib
import json
import os
from pathlib import Path,PurePosixPath
import re
import subprocess
import sys


PIN='7a5bc8876d434df1cc3d05624c865aa8dfab39d2'
ROOT=Path(__file__).resolve().parents[2]
FIXTURES=('F1','F2','F3','F4','F5','F6','F7','F4-linked')
REQUIRED_SOFTWARE_ROWS={'previewCapture':'E','apiExports':'K','identityRegistry':'K',
                        'thirdPartyF7':'K','receiverPreparation':'K','coLoadReceiver':'K'}
PRODUCER_TARGETS=('m5_capture_pair','m5_ndi_transport','m5_coload_transport')
PRODUCER_FIXTURES=('fixtures/frame-oracle/frame-oracle.ograf.json','fixtures/frame-oracle/graphic.mjs')

def valid_head(head):
    if not isinstance(head,str) or re.fullmatch(r'[0-9a-f]{40}',head) is None:raise ValueError('invalid software head')

def require_complete(rows,head):
    """One readiness predicate. A row head is optional, but cannot contradict the envelope."""
    valid_head(head)
    if not isinstance(rows,dict):raise ValueError('software rows must be an object: '+', '.join(REQUIRED_SOFTWARE_ROWS))
    problems=[]
    for name in dict.fromkeys((*REQUIRED_SOFTWARE_ROWS,*rows)):
        row=rows.get(name)
        if name in REQUIRED_SOFTWARE_ROWS and (not isinstance(row,dict) or row.get('status')!='PASS'):
            problems.append(name+' missing/nonPASS')
        elif isinstance(row,dict) and row.get('status')=='FAIL':problems.append(name+' FAIL')
        if isinstance(row,dict) and 'head' in row and row['head']!=head:problems.append(name+' head mismatch')
    if problems:raise ValueError('software integration incomplete: '+', '.join(problems))

def native_suites(text):
    sections=re.split(r'Running tests/(editor_cef|editor_load_cef)\.rs',text)
    if len(sections)!=5:raise ValueError('both exact native editor targets must execute')
    rows=[]
    for target,body in zip(sections[1::2],sections[2::2]):
        matches=re.findall(r'test result: ok\. (\d+) passed; 0 failed; 0 ignored;',body)
        if len(matches)!=1 or int(matches[0])==0:raise ValueError('native suite did not pass nonempty cases')
        rows.append(dict(target=target,passed=int(matches[0])))
    if {r['target'] for r in rows}!={'editor_cef','editor_load_cef'}:raise ValueError('native target repeated')
    if 'capture_and_thumbnail_restore_playing_nonzero_and_current_capture_does_not_pause' not in text:raise ValueError('playing-nonzero restore test not exercised')
    return rows

def regular(root,name,limit=None):
    if not isinstance(name,str):raise ValueError('unsafe evidence path')
    relative=PurePosixPath(name)
    if not name or relative.is_absolute() or '..' in relative.parts or '\\' in name or ':' in name:raise ValueError('unsafe evidence path')
    path=root/name
    if path.resolve()!=path or path.is_symlink() or not path.is_file() or (limit is not None and path.stat().st_size>limit):raise ValueError('unsafe/oversized evidence')
    return path

def read(root,name,limit=4*1024*1024):return regular(root,name,limit).read_bytes()
def obj(root,name):return json.loads(read(root,name))
def file_sha(root,name):
    digest=hashlib.sha256()
    with regular(root,name).open('rb') as stream:
        for block in iter(lambda:stream.read(1024*1024),b''):digest.update(block)
    return digest.hexdigest()

def bound_sha(root,name,expected):
    if not isinstance(expected,str) or re.fullmatch(r'[0-9a-f]{64}',expected) is None:raise ValueError('invalid SHA256')
    if file_sha(root,name)!=expected:raise ValueError('artifact hash mismatch: '+name)

def checked_log(base,record,head):
    if record['head']!=head or type(record['exitCode']) is not int or record['exitCode']!=0:raise ValueError('stale/failed producer execution')
    log=read(base,record['log'])
    if not log.strip() or hashlib.sha256(log).hexdigest()!=record['logSha256']:raise ValueError('empty/tampered producer log')
    return log.decode('utf-8')

def unit_suite(text):
    """Direct libtest output, not a PASS label or a successful zero-selection process."""
    running=re.findall(r'^running (\d+) tests?\s*$',text,re.M)
    summaries=re.findall(r'^test result: ok\. (\d+) passed; 0 failed; (\d+) ignored; 0 measured; (\d+) filtered out;[^\n]*$',text,re.M)
    cases=re.findall(r'^test [\w:]+ \.\.\. ok\s*$',text,re.M)
    ignored=re.findall(r'^test [\w:]+ \.\.\. ignored[^\n]*$',text,re.M)
    if len(running)!=1 or len(summaries)!=1 or 'test result: FAILED' in text:raise ValueError('nonempty successful unit suite required')
    passed,skipped,_=map(int,summaries[0])
    if passed==0 or passed!=len(cases) or skipped!=len(ignored) or int(running[0])!=passed+skipped:raise ValueError('unit cases not exercised')
    return passed

def producer_receipt(root,base,head,name,required_controls):
    receipt=obj(base,name)
    if receipt['format']!='m5-producer-software/1' or receipt['head']!=head:raise ValueError('stale/invalid producer receipt')
    built=receipt['built'];package=receipt['package'];package_name='target/kit/m5-'+head+'-bootstrap-01'
    if package['root']!=package_name:raise ValueError('producer requires retained same-head bootstrap-01 candidate')
    packaged=root/package_name
    bound_sha(packaged,'inventory.json',package['inventorySha256']);inventory=obj(packaged,'inventory.json')
    if not isinstance(inventory,dict):raise ValueError('producer inventory must be an object')
    # Check containment for every listed entry; required artifact bytes are checked below.
    for entry in inventory:regular(packaged,entry)
    if read(packaged,'VERSION').decode().strip()!=head:raise ValueError('bootstrap VERSION differs from head')
    bound_sha(packaged,'VERSION',inventory['VERSION'])
    expected_built={'target/m5-tests/'+target for target in PRODUCER_TARGETS}
    expected_files={'bin/tests/'+target for target in PRODUCER_TARGETS}|set(PRODUCER_FIXTURES)
    if set(built)!=expected_built or set(package['files'])!=expected_files:raise ValueError('all producer binaries and fixture assets required')
    for path,digest in built.items():bound_sha(root,path,digest)
    for path,digest in package['files'].items():
        bound_sha(packaged,path,digest)
        if inventory[path]!=digest:raise ValueError('producer artifact not inventory bound: '+path)
        original='target/m5-tests/'+path.removeprefix('bin/tests/') if path.startswith('bin/tests/') else path
        bound_sha(root,original,digest)
    controls=receipt['controls'];seen=set();counts=[]
    if not isinstance(controls,list):raise ValueError('producer controls must be a list')
    for control in controls:
        target=control['name']
        if target not in PRODUCER_TARGETS or target in seen:raise ValueError('unknown/repeated producer unit target')
        seen.add(target);executable='bin/tests/'+target
        if control['executable']!=package_name+'/'+executable or control['executableSha256']!=package['files'][executable]:raise ValueError('control executable is not the bound packaged/built artifact')
        counts.append(unit_suite(checked_log(base,control,head)))
    if not set(required_controls)<=seen:raise ValueError('missing unit controls: '+', '.join(sorted(set(required_controls)-seen)))
    lossless=receipt['lossless'];checked_log(base,lossless,head)
    raw=read(base,lossless['summary'])
    if hashlib.sha256(raw).hexdigest()!=lossless['summarySha256']:raise ValueError('lossless summary hash mismatch')
    summary=json.loads(raw)
    if summary['head']!=head or summary['verdict']!='PASS' or summary['qualification'] is not False:raise ValueError('stale/invalid lossless summary')
    results=summary['results']
    if not isinstance(results,list) or not results or {r['fixture'] for r in results}!=set(FIXTURES):raise ValueError('complete all-eight natural lossless results required')
    for row in results:
        if row['verdict']!='PASS' or type(row['processExitCode']) is not int or row['processExitCode']!=0:raise ValueError('lossless execution did not PASS')
        judgement=row['lossless'];absolute=judgement['absolute']
        if judgement['identityMatches'] is not True or judgement['timeMatches'] is not True or absolute['passed'] is not True:raise ValueError('lossless identity/time/pixels refused')
        if type(absolute['failedComponents']) is not int or absolute['failedComponents']!=0 or type(absolute['comparedComponents']) is not int or absolute['comparedComponents']<=0:raise ValueError('nonempty lossless comparison required')
    return 'exact-head built/bootstrap inventory hashes, '+str(sum(counts))+' unit cases and all-eight natural lossless receipts; software integration only, NOT physical/NDI/co-load qualification'

def software_rows(root,head):
    valid_head(head)
    base=root/'target/m5-evidence'/head;rows={}
    def check(name,exists,fn):
        if not (base/exists).exists() and not (base/exists).is_symlink():return
        owner=REQUIRED_SOFTWARE_ROWS[name]
        try:detail=fn();rows[name]=dict(status='PASS',owner=owner,head=head,reason=detail)
        except (OSError,ValueError,AssertionError,KeyError,TypeError,AttributeError) as error:rows[name]=dict(status='FAIL',owner=owner,head=head,reason='software receipt refused: '+str(error))
    def native():
        receipt=obj(base,'native.json');assert receipt['head']==head and receipt['exitCode']==0
        log=read(base,'native.log');assert hashlib.sha256(log).hexdigest()==receipt['logSha256']
        counts=native_suites(log.decode());assert counts==receipt['suites']
        return 'real editor_cef + editor_load_cef, including playing-at-nonzero restore: '+str(sum(r['passed'] for r in counts))+' passed; development host, not M2 co-load'
    def api():
        report=obj(base,'api/result.json');assert report['head']==head
        assert [r['fixture'] for r in report['fixtures']]==list(FIXTURES)
        from api_author import qualify,reference_points
        for row in report['fixtures']:
            assert row['status']=='PASS';case=base/'api'/row['fixture'];receipt=obj(case,'receipt.json');qualify(receipt)
            from registry import entry_from_export
            assert receipt['identityRegistryEntry']==entry_from_export(row['fixture'],receipt,read(case,'export.zip'))
            assert hashlib.sha256(read(case,'export.zip')).hexdigest()==receipt['exportSha256']==row['exportSha256']
            refs=obj(case,'references.json');assert [r['name'] for r in refs]==[r['name'] for r in reference_points(row['fixture'])]
            for ref in refs:
                png=read(case,ref['png']);assert png[:8]==b'\x89PNG\r\n\x1a\n'
                assert hashlib.sha256(png).hexdigest()==ref['identity']['hash']
                assert ref['identity']['clean'] is True and ref['identity']['sourceKind']=='designed'
                assert ref['identity']['segmentId']==ref['segment'] and ref['identity']['timeMs']==ref['timeMs']
                assert ref['identity']['raster']['width']==1920 and ref['identity']['raster']['height']==1080
            assert obj(case,'readback.json')['verdict']=='PASS'
        return 'eight real Edit API create/load/save/export/schema-reimports with independent native PNG references; not Tauri gestures or NDI'
    def registry_proof():
        from registry import assemble,entry_from_export,parse,schema,validate
        proof=obj(base,'api/identity-registry-receipt.json');raw=read(base,'api/identity-registry.json')
        assert proof['head']==head and proof['registrySha256']==hashlib.sha256(raw).hexdigest()
        assert proof['schemaSha256']==hashlib.sha256((root/'schemas/m5-identity-registry-v1.schema.json').read_bytes()).hexdigest()
        document=parse(raw);validate(document,schema());entries=[]
        for fixture in FIXTURES:
            case=base/'api'/fixture;receipt=obj(case,'receipt.json')
            entries.append(entry_from_export(fixture,receipt,read(case,'export.zip')))
        assert document==assemble(entries)
        return 'eight real authoring receipts, exact exported document/segment IDs and hashes; validated against R registry schema; not NDI qualification'
    def smoke():
        run=obj(base,'thirdparty/result.json');browser=obj(base,'thirdparty/browser/result.json');expected=obj(base,'api/F7/F7-expectations.json')
        assert run['verdict']=='PASS' and run['removed'] is True and run['sourceCommit']==PIN and run['smokeExit']==0
        assert expected['sourceHead']==head and expected['exportSha256']==hashlib.sha256(read(base,'api/F7/export.zip')).hexdigest()
        assert browser['verdict']=='PASS' and browser['sourceCommit']==PIN and browser['errors']==[] and browser['blockedRequests']==[]
        stages=browser['stages'];assert len(stages)==16
        assert [s['name'] for s in stages]==[p for p in ['empty','load','play','step','update','action','stop','clear'] for _ in range(2)]
        assert all(s['maxError']<=2 and s['failedComponents']==0 for s in stages)
        return 'actual API-authored F7; pinned server; eight stages/two fresh observations each; unchanged pixel/error rules; owned container removal verified; online lane only'
    check('previewCapture','native.json',native)
    check('apiExports','api/result.json',api)
    check('identityRegistry','api/identity-registry-receipt.json',registry_proof)
    check('thirdPartyF7','thirdparty/result.json',smoke)
    check('receiverPreparation','receiver-preparation.json',lambda:producer_receipt(root,base,head,'receiver-preparation.json',('m5_ndi_transport','m5_capture_pair')))
    check('coLoadReceiver','coload-receiver.json',lambda:producer_receipt(root,base,head,'coload-receiver.json',('m5_coload_transport',)))
    return rows

def head():return subprocess.check_output(['git','-C',str(ROOT),'rev-parse','HEAD'],text=True).strip()
def quiet():
    script=os.environ.get('NOPLAYOUT_M5_QUIET_WINDOW')
    if not script:raise ValueError('explicit Studio quiet waiter required')
    while True:
        rc=subprocess.call(['bash',script])
        if rc==0:return
        if rc!=75:raise ValueError('quiet waiter failed')
def main():
    p=argparse.ArgumentParser();p.add_argument('operation',choices=['native','api','smoke','inspect']);args=p.parse_args()
    stamp=head();base=ROOT/'target/m5-evidence'/stamp;base.mkdir(parents=True,exist_ok=True)
    if args.operation!='inspect' and subprocess.check_output(['git','-C',str(ROOT),'status','--porcelain'],text=True).strip():raise ValueError('commit source before collecting exact-head evidence')
    rc=0
    if args.operation=='native':
        quiet()
        with (base/'native.log').open('xb') as log:
            run=subprocess.run(['cargo','test','-p','noplayout-core','--test','editor_cef','--test','editor_load_cef','--','--ignored','--test-threads=1','--nocapture'],cwd=ROOT,stdout=log,stderr=subprocess.STDOUT)
        receipt=dict(head=stamp,exitCode=run.returncode,logSha256=hashlib.sha256((base/'native.log').read_bytes()).hexdigest(),suites=[])
        rc=run.returncode
        if rc==0:
            try:receipt['suites']=native_suites((base/'native.log').read_text())
            except ValueError as error:receipt['error']=str(error);rc=1
        (base/'native.json').write_text(json.dumps(receipt,indent=2)+'\n')
    elif args.operation=='api':
        quiet()
        env=dict(os.environ);env.pop('NOPLAYOUT_M5_TEST_HOOKS',None)
        with (base/'api-build.log').open('xb') as log:
            subprocess.run(['cargo','build','--locked','-p','noplayout-core','-p','noplayout-output'],cwd=ROOT,env=env,stdout=log,stderr=subprocess.STDOUT,check=True)
        quiet();rc=subprocess.call([sys.executable,str(ROOT/'scripts/m5/api_author.py'),'--output',str(base/'api')],cwd=ROOT)
    elif args.operation=='smoke':
        quiet();rc=subprocess.call([sys.executable,str(ROOT/'scripts/m5/thirdparty.py'),str(base/'api/F7'),str(base/'thirdparty')],cwd=ROOT)
    if head()!=stamp:raise ValueError('head changed during qualification')
    if args.operation!='inspect' and subprocess.check_output(['git','-C',str(ROOT),'status','--porcelain'],text=True).strip():raise ValueError('source changed during qualification')
    rows=software_rows(ROOT,stamp);print(json.dumps(dict(head=stamp,rows=rows),indent=2))
    if args.operation=='inspect':require_complete(rows,stamp)
    if any(row['status']=='FAIL' for row in rows.values()):return 1
    return rc
if __name__=='__main__':
    try:raise SystemExit(main())
    except (ValueError,OSError,subprocess.SubprocessError) as error:print('M5 software evidence FAIL: '+str(error),file=sys.stderr);raise SystemExit(1)

#!/usr/bin/env python3
"""Run isolated M5 checks. Missing upstream authoring/captures fail, never become passes."""
import datetime
import json
import os
from pathlib import Path
import subprocess
import sys
import time
import ast
import shutil
import signal
import socket
import stat
import zipfile
from pathlib import PurePosixPath
from typing import Any

ROOT=Path(__file__).resolve().parents[2]
INPUTS={'image-a':'image-a.png','image-b':'image-b.png','reference':'reference.png',
        'reference-video':'reference.mp4','forbidden-font':'forbidden.ttf',
        'invalid-package':'invalid.zip','coded-package':'coded.zip',
        'native-ready':'native-ready','native-destination':'native-destination','native-cancel':'native-destination'}

def respond_manual(request,inputs,record,prompt=input):
    if request.is_symlink() or request.stat().st_size>4096:raise ValueError('manual picker request refused')
    body=json.loads(request.read_text())
    if set(body)!={'requestId','asset','filename'} or type(body['requestId']) is not int or body['requestId']<=0:raise ValueError('invalid manual picker request')
    if INPUTS.get(body['asset'])!=body['filename']:raise ValueError('unknown manual picker input')
    selected=inputs/body['filename']
    folder=body['asset'] in ('native-destination','native-cancel')
    if selected.is_symlink() or not (selected.is_dir() if folder else selected.is_file()):raise ValueError('manual picker input missing')
    if body['asset']=='native-ready':
        from native import INSTRUCTIONS
        message=INSTRUCTIONS
    elif body['asset']=='native-cancel':message='Keep the sheet open at least five seconds while test graphics advance, click Cancel in that sheet, then press Enter here. Type cancel to abort the test: '
    elif folder:message='Keep the sheet open at least five seconds while test graphics advance, choose '+str(selected)+', then press Enter here. Type cancel to abort: '
    else:message="Couldn't choose the file automatically. In noPlayout, choose this file:\n  "+str(selected)+"\nThen press Enter here. To stop, type cancel and press Enter:"
    answer=prompt(message)
    reply=dict(requestId=body['requestId'],confirmed=answer.strip()=='')
    record(dict(path='manual',asset=body['asset'],**reply))
    response=request.with_name('manual-response-'+str(body['requestId'])+'.json')
    # Atomic publication: native reader must never observe half of a response.
    pending=response.with_suffix('.pending')
    with pending.open('x') as out:json.dump(reply,out)
    if response.exists():raise ValueError('manual picker response already exists')
    pending.rename(response)

def run_app(argv,env,log,picker_log,prompt=input):
    profile=Path(env['NOPLAYOUT_DATA_DIR']);seen=set();started=time.monotonic()
    native_mode=argv[-1]=='native-transfer';checks=None
    if native_mode:
        from native_runner import Checkpoints
        checks=Checkpoints(profile,Path(env['NOPLAYOUT_M5_INPUTS']),picker_log)
    with subprocess.Popen(argv,env=env,cwd=ROOT,stdout=log,stderr=subprocess.STDOUT,start_new_session=True) as child:
        try:
            while child.poll() is None:
                if time.monotonic()-started>(1230 if native_mode else 330):raise ValueError('authoring app exceeded operation bound')
                for request in sorted((profile/'m5-acceptance').glob('manual-request-*.json')):
                    if request.name in seen:continue
                    respond_manual(request,Path(env['NOPLAYOUT_M5_INPUTS']),picker_log,prompt)
                    seen.add(request.name)
                if checks:checks.process(prompt)
                time.sleep(.1)
            return child.returncode
        finally:
            # This process group was created exclusively for this isolated app run.
            # Never signal a discovered/live engine or noComms process.
            try:os.killpg(child.pid,signal.SIGTERM)
            except ProcessLookupError:pass
            if child.poll() is None:
                child.terminate()
                try:child.wait(timeout=10)
                except subprocess.TimeoutExpired:child.kill();child.wait()

def export_payload(source):
    try:
        with zipfile.ZipFile(source) as archive:
            names=archive.namelist();info=archive.infolist()
            if len(names)>10000 or len(names)!=len(set(names)) or sum(i.file_size for i in info)>256*1024*1024:raise ValueError('invalid export inventory')
            for item in info:
                path=PurePosixPath(item.filename)
                if path.is_absolute() or '..' in path.parts or '\\' in item.filename or ':' in item.filename or stat.S_ISLNK(item.external_attr>>16):raise ValueError('unsafe export inventory')
            manifests=[n for n in names if n.endswith('.ograf.json')]
            if len(manifests)!=1 or 'noplayout.designed.json' not in names:raise ValueError('Designed export manifest/sidecar missing')
            if archive.getinfo(manifests[0]).file_size>4*1024*1024 or archive.getinfo('noplayout.designed.json').file_size>4*1024*1024:raise ValueError('export JSON exceeds bound')
            return dict(manifest=json.loads(archive.read(manifests[0])),documentText=archive.read('noplayout.designed.json').decode('utf8'),inventory=names)
    except (zipfile.BadZipFile,KeyError,UnicodeError) as error:raise ValueError('invalid export archive') from error

def test_settings(path,port):
    # Reuse only the canonical pure settings factory, never import legacy kit startup,
    # fixture reads or profile-discovery code. This source is covered by kit inventory.
    definitions=[n for n in ast.parse(path.read_text()).body if isinstance(n,ast.FunctionDef) and n.name=='settings']
    if len(definitions)!=1 or definitions[0].decorator_list:raise ValueError('canonical settings factory differs')
    namespace:dict[str,Any]={'__builtins__':{'str':str}}
    body:list[ast.stmt]=list(definitions)
    exec(compile(ast.Module(body=body,type_ignores=[]),str(path),'exec'),namespace)
    return namespace['settings'](port)

def behaviour_inputs(root,destination):
    """Derived rejection vectors in the owned run, never modify pinned font/fixtures."""
    shutil.copy2(root/'fixtures/designed/acceptance/inputs/image-b.png',destination/'reference.png')
    font=bytearray((root/'fixtures/designed/fonts/Barlow-SemiBold.ttf').read_bytes())
    tables=int.from_bytes(font[4:6],'big');found=False
    for entry in range(12,12+16*tables,16):
        if font[entry:entry+4]==b'OS/2':
            offset=int.from_bytes(font[entry+8:entry+12],'big')
            if offset+10>len(font):raise ValueError('font table outside source')
            font[offset+8:offset+10]=(2).to_bytes(2,'big');found=True;break
    if not found:raise ValueError('reviewed font OS/2 table missing')
    (destination/'forbidden.ttf').write_bytes(font)
    with zipfile.ZipFile(destination/'invalid.zip','x') as archive:archive.writestr('invalid.ograf.json','{}')
    package=root/'fixtures/basketball-ograf-package/bball-lower-third'
    with zipfile.ZipFile(destination/'coded.zip','x') as archive:
        for path in sorted(package.rglob('*')):
            if path.is_symlink():raise ValueError('coded fixture symlink refused')
            if path.is_file():archive.write(path,path.relative_to(package).as_posix())

def author_scenarios(root,profile,result_dir,env,runner=run_app):
    inputs=root/'fixtures/designed/acceptance/inputs'
    for name in ('image-a.png','image-b.png'):
        if (inputs/name).is_symlink() or not (inputs/name).is_file():raise ValueError('required generic authoring input missing')
    required=('bin/noplayout-app','bin/noplayout-engine','scripts/lib/show-kit.py','scripts/m5/export-check.mjs','web/shared/designed.ts')
    if any(not (root/p).is_file() for p in required):raise ValueError('integrated authoring binaries/helpers missing')
    staged=root/'work/inputs'/profile.name
    staged.mkdir(parents=True,exist_ok=False)
    outcomes=[]
    # No document preloads/API authoring. Each fixture starts at ordinary New controls.
    for fixture in ('F1','F2','F3','F4','F5','F6','F7','F4-linked','behaviours'):
        data=profile/fixture;data.mkdir(parents=True,exist_ok=False)
        fixture_inputs=staged/fixture;shutil.copytree(inputs,fixture_inputs)
        (fixture_inputs/'native-destination').mkdir(exist_ok=False)
        if fixture=='behaviours':behaviour_inputs(root,fixture_inputs)
        with socket.socket() as reservation:
            reservation.bind(('',0));port=reservation.getsockname()[1]
        (data/'settings.json').write_text(json.dumps(test_settings(root/'scripts/lib/show-kit.py',port)))
        current=dict(env,NOPLAYOUT_DATA_DIR=str(data),NOPLAYOUT_M5_INPUTS=str(fixture_inputs),NOPLAYOUT_ENGINE=str(root/'bin/noplayout-engine'))
        outcome=dict(fixture=fixture,verdict='FAIL')
        try:
            with (result_dir/(fixture+'.log')).open('x') as log,(result_dir/(fixture+'-picker-paths.jsonl')).open('x') as paths:
                def record(row):paths.write(json.dumps(row)+'\n');paths.flush()
                code=runner([str(root/'bin/noplayout-app'),'--m5-scenario',fixture],current,log,record)
            receipt_path=data/'m5-acceptance/result.json'
            if not receipt_path.is_file():raise ValueError('app result missing; retained original log')
            receipt=json.loads(receipt_path.read_text())
            if code or receipt.get('scenario')!=fixture or receipt.get('status')!='passed' or receipt.get('evidence')!='real-tauri-control-sequence' or not receipt.get('actions'):raise ValueError('real authoring did not pass; retained its result')
            for action in receipt['actions']:
                if action.get('action',{}).get('kind')=='picker' and action.get('pickerPath',{}).get('path') not in ('system-events','manual'):raise ValueError('picker path evidence missing')
            archive=fixture_inputs/'native-destination/M5-fixture.zip'
            if archive.is_symlink() or not archive.is_file() or archive.stat().st_size>2*1024*1024:raise ValueError('real bounded native ZIP export missing')
            payload=export_payload(archive)
            check=subprocess.run(['node',str(root/'scripts/m5/export-check.mjs'),fixture],input=json.dumps(payload),text=True,capture_output=True,env=current,timeout=30)
            (result_dir/(fixture+'-readback.log')).write_text(check.stdout+check.stderr)
            if check.returncode:raise ValueError('export schema/default read-back failed')
            exports=root/'work/exports'/profile.name;exports.mkdir(parents=True,exist_ok=True)
            shutil.copy2(archive,exports/(fixture+'.zip'))
            outcome.update(verdict='PASS',export=str((exports/(fixture+'.zip')).relative_to(root)),readback=json.loads(check.stdout))
        except (ValueError,OSError,subprocess.SubprocessError) as error:outcome['reason']=str(error)
        outcomes.append(outcome)
        (result_dir/'authoring.json').write_text(json.dumps(dict(evidence='real authoring/export only, not receiver acceptance',fixtures=outcomes),indent=2)+'\n')
    return outcomes

def collect_recovery(root,profile,head,call,collected):
    """Run BOTH targets and retain BOTH receipt outcomes before judging the aggregate."""
    for name in ('cef_designed_protocol','designed_recovery'):
        row:dict[str,Any]=dict(target=name,receipt=None,errors=[])
        try:
            call([str(root/'bin/tests'/name),'--ignored','--test-threads=1','--nocapture'])
        except (ValueError,OSError,subprocess.SubprocessError) as error:
            row['errors'].append(str(error))
        # Read exact target names: a receipt from the other executable cannot stand in for it.
        try:
            receipt=json.loads((profile/('m5-recovery-'+name+'.json')).read_text())
            row['receipt']=receipt
            if not isinstance(receipt,dict) or receipt.get('head')!=head:
                raise ValueError('receipt head is missing or stale')
            cases=receipt.get('cases')
            if not isinstance(cases,list) or not cases:
                raise ValueError('receipt contains no executed cases')
            names=set()
            for case in cases:
                if not isinstance(case,dict) or not isinstance(case.get('name'),str) or not case['name'] or case['name'] in names or case.get('verdict')!='PASS' or not isinstance(case.get('detail'),str):
                    raise ValueError('receipt case is failed, malformed or repeated')
                names.add(case['name'])
        except (ValueError,OSError) as error:
            row['errors'].append(str(error))
        collected.append(row)
    if any(row['errors'] for row in collected):
        raise ValueError('Recovery failed; both targets and their receipt outcomes were retained.')

def recovery_environment(root):
    engine=root/'bin/recovery/noplayout-engine'
    if not engine.is_file() or engine.is_symlink():raise ValueError('dedicated recovery engine missing; ordinary engine is not a fallback')
    from evidence import read
    from registry import parse,validate
    import hashlib
    registry_name='work/prepared/identity-registry.json'
    proof_name='work/prepared/identity-registry-receipt.json'
    schema_name='schemas/m5-identity-registry-v1.schema.json'
    try:
        inventory=parse(read(root,'inventory.json'))
        if type(inventory) is not dict:raise ValueError('invalid inventory')
        content={}
        for name in (registry_name,proof_name,schema_name):
            content[name]=read(root,name)
            if inventory.get(name)!=hashlib.sha256(content[name]).hexdigest():raise ValueError('inventory hash mismatch')
        proof=parse(content[proof_name]);head=read(root,'VERSION',128).decode().strip()
        if len(head)!=40 or any(c not in '0123456789abcdef' for c in head):raise ValueError('invalid version')
        if proof['format']!='m5-identity-registry-receipt/1' or proof['head']!=head:raise ValueError('receipt identity mismatch')
        if proof['registrySha256']!=hashlib.sha256(content[registry_name]).hexdigest():raise ValueError('receipt registry hash mismatch')
        if proof['schemaSha256']!=hashlib.sha256(content[schema_name]).hexdigest():raise ValueError('receipt schema hash mismatch')
        validate(parse(content[registry_name]),parse(content[schema_name]))
    except (OSError,ValueError,KeyError,TypeError,UnicodeError):
        raise ValueError('recovery registry missing, stale, unsafe or hash-unverified; requalify the kit') from None
    return dict(NOPLAYOUT_BIN=str(engine.parent),NOPLAYOUT_OUTPUT=str(root/'bin/noplayout-output'),
                NOPLAYOUT_RENDERER=str(root/'bin/noplayout-renderer.app/Contents/MacOS/noplayout-renderer'),
                NOPLAYOUT_M5_IDENTITY_REGISTRY=str(root/registry_name))

def subprocess_stdio(mode,log) -> dict[str,Any]:
    # COLOAD has live readiness/leave prompts; hiding stdout in a file would
    # consume its five-second teardown window before the operator could see it.
    # Structured samples, step events, observer errors and result stay on disk.
    return dict(stdout=None,stderr=None) if mode=='coload' else dict(stdout=log,stderr=subprocess.STDOUT)

def main():
    if ROOT!=Path('/Users')/'Shared'/'noplayout-kit-m5':raise ValueError('run only from the installed isolated M5 kit')
    mode=sys.argv[1]
    stamp=datetime.datetime.now(datetime.timezone.utc).strftime('%Y%m%dT%H%M%SZ')+'-'+str(os.getpid())
    result_dir=ROOT/'results'/stamp;result_dir.mkdir(parents=True,exist_ok=False)
    profile=ROOT/'work'/'profiles'/stamp;profile.mkdir(parents=True,exist_ok=False)
    env={k:v for k,v in os.environ.items() if not k.startswith('NOPLAYOUT_')}
    env.update(NOPLAYOUT_DATA_DIR=str(profile),NOPLAYOUT_HOST_DIR=str(ROOT/'bin/host'),NOPLAYOUT_BIN=str(ROOT/'bin'),TMPDIR=str(ROOT/'work'))
    report: dict = dict(mode=mode,head=(ROOT/'VERSION').read_text().strip(),verdict='FAIL',checks=[])
    def call(argv):
        index=len(report['checks'])
        with (result_dir/(str(index)+'.log')).open('x') as log:
            result=subprocess.run(argv,env=env,cwd=ROOT,**subprocess_stdio(mode,log),timeout=2100 if mode=='coload' else 600)
        report['checks'].append(dict(command=Path(argv[0]).name,exitCode=result.returncode))
        if result.returncode:raise ValueError('A required M5 operation failed; retained its log.')
    try:
        if mode=='recovery':
            env.update(recovery_environment(ROOT))
            report['recoveryReceipts']=[]
            collect_recovery(ROOT,profile,report['head'],call,report['recoveryReceipts'])
        elif mode=='ndi':
            from ndi_front import run_front
            from receiver_adapter import preflight
            prepared=ROOT/'work/prepared'
            front=run_front(ROOT,result_dir/'ndi-front',prepared,prepared/'document-seed',ROOT/'bin/recovery/noplayout-engine',ROOT/'bin/tests/m5_capture_pair',ROOT/'bin/tests/m5_ndi_transport',bundle=ROOT)
            report['ndiFrontRows']=front
            if any(row['status']!='PASS' for row in front.values()):raise ValueError('NDI front lane failed; long series was not started. Exact runtime paths and original results retained.')
            long=result_dir/'natural';long.mkdir()
            report['losslessNatural']=preflight(prepared,prepared/'document-seed',ROOT/'bin/recovery/noplayout-engine',long,['F4','F1','F2','F3','F5','F6','F7','F4-linked'])
            report['scope']='front-lane F1 four-plane plus all-eight natural LOSSLESS only; not all-fixture NDI/co-load qualification'
            # Preserve the original all-fixture four-plane gate. The front F1
            # positive and the long lossless run cannot stand in for this matrix.
            for fixture in range(1,8):
                capture=ROOT/'work/captures'/('F'+str(fixture))
                call([str(ROOT/'bin/m5-judge'),str(capture)])
        elif mode=='author':
            outcomes=author_scenarios(ROOT,profile,result_dir,env)
            report['checks']=outcomes
            if any(row['verdict']!='PASS' for row in outcomes):raise ValueError('At least one real authoring/read-back scenario failed; see retained logs.')
        elif mode=='native-transfer':
            from native_runner import run_native
            report['checks']=run_native(ROOT,profile,result_dir,env,run_app,test_settings)
            if any(row['verdict']!='PASS' for row in report['checks']):raise ValueError('Native no-hang or filesystem evidence failed; see retained samples/audit.')
        elif mode=='coload':
            from coload_runner import run_coload
            run_coload(ROOT,result_dir,stamp,call)
        elif mode=='thirdparty':
            base=input('Local pinned ograf-server URL: ').strip()
            call(['node',str(ROOT/'tests/third-party/ograf-server/smoke.mjs'),base,str(ROOT/'work/exports/F7.zip'),str(ROOT/'work/exports/F7-expectations.json'),str(result_dir/'thirdparty')])
        else:raise ValueError('Unknown compiled M5 mode.')
        report['verdict']='PASS'
    except (ValueError,OSError,EOFError,subprocess.SubprocessError) as error:report['reason']=str(error)
    (result_dir/'result.json').write_text(json.dumps(report,indent=2)+'\n')
    print('M5 '+mode+' '+report['verdict']);return 0 if report['verdict']=='PASS' else 1
if __name__=='__main__':sys.exit(main())

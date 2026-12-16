#!/usr/bin/env python3
"""M5 kit inventory, installation boundary and guarded launch. No production profile reuse."""
import argparse
import hashlib
import json
import os
from pathlib import Path,PurePosixPath
import shutil
import subprocess
import sys
import tarfile
from typing import Any

ROOT=Path(__file__).resolve().parents[2]
RECEIVER_STOP=('R r11 editor identity interface is implemented and reviewed; '
               'report-fb3b76a.txt publication STOP lifted by r12; '
               'r13 requires receipt-bound natural first-frame qualification and the independent four-plane controls; '
               'K r12 preflight-03 explicitCut is a retained out-of-domain diagnostic, not a product defect or judge positive; '
               'r15 merged R 68d3e31 corrects the historical method 504 and caps long OUT at 4000 ms; fresh natural sampling and the complete independent receiver matrix remain unqualified; '
               'no tolerance or pixel changes and no inferred receiver PASS')
INSTALL=Path('/Users')/'Shared'/'noplayout-kit-m5'
LAUNCHERS=['RUN-M5-'+name+'.command' for name in ('AUTHOR','NDI','RECOVERY','COLOAD','THIRDPARTY','NATIVE')]
DOUBLE_CLICK_ORDER=['RUN-M5-NDI.command','RUN-M5-NATIVE.command','RUN-M5-AUTHOR.command','RUN-M5-RECOVERY.command','RUN-M5-COLOAD.command']
COLOAD_FIXTURE_FILES=['fixtures/frame-oracle/frame-oracle.ograf.json','fixtures/frame-oracle/graphic.mjs']
BUILD_PRODUCTS=['target/release/'+name for name in ('noplayout-app','noplayout-engine','noplayout-output','noplayout-oracle','m5-judge')]+[
    'target/release/noplayout-renderer.app/Contents/MacOS/noplayout-renderer',
    'target/m5-tests/cef_designed_protocol','target/m5-tests/designed_recovery','target/m5-tests/noplayout-engine-recovery',
    'target/m5-tests/m5_capture_pair','target/m5-tests/m5_ndi_transport','target/m5-tests/m5_coload_transport']
REQUIRED=['bin/noplayout-app','bin/noplayout-engine','bin/noplayout-output','bin/noplayout-oracle','bin/m5-judge',
          'bin/host/renderer.html','bin/host/ograf-host.js','bin/designed/runtime.mjs',
          'bin/designed/runtime.sources.json','bin/noplayout-renderer.app/Contents/MacOS/noplayout-renderer',
          'bin/tests/cef_designed_protocol','bin/tests/designed_recovery',
          'bin/tests/m5_capture_pair','bin/tests/m5_ndi_transport','bin/tests/m5_coload_transport',
          'scripts/m5/ndi_front.py','scripts/m5/ndi_matrix.py','scripts/m5/native_matrix.py',
          'scripts/m5/capture_series.py','scripts/m5/coload_receiver.py','scripts/m5/buffer_vectors.py',
          'scripts/m5/receiver_coverage.py','scripts/m5/api-viewer.mjs',
          'scripts/m5/receiver_adapter.py','scripts/m5/reference_setup.py','scripts/m5/capture_storage.py',
          'scripts/m5/identity_native.py','scripts/m5/api_author.py','scripts/m5/evidence.py',
          'bin/recovery/noplayout-engine',
          'scripts/m5/kit.py','scripts/m5/co-load.py','scripts/m5/run.py',
          'scripts/m5/observer.py','scripts/m5/coload_runner.py',
          'scripts/m5/registry.py','schemas/m5-identity-registry-v1.schema.json',
          'scripts/m5/native.py','scripts/m5/native_runner.py','scripts/m5/NATIVE-M2.md',
          'scripts/m5/cadence.py','scripts/m5/CADENCE.md','cadence-diagnostic.json',
          'fixtures/designed/fonts/Barlow-SemiBold.ttf','fixtures/designed/fonts/OFL-Barlow.txt',
          'fixtures/basketball-ograf-package/bball-lower-third/bball-lower-third.ograf.json',
          'fixtures/basketball-ograf-package/bball-sponsor-bug/bball-sponsor-bug.ograf.json',
          'scripts/m5/export-check.mjs','scripts/lib/show-kit.py','web/shared/designed.ts',
          'fixtures/designed/acceptance/inputs/image-a.png','fixtures/designed/acceptance/inputs/image-b.png',
          'tests/third-party/ograf-server/smoke.mjs','tests/third-party/ograf-server/Dockerfile',
          'fixtures/designed/acceptance/scenarios.json','VERSION','inventory.json']+COLOAD_FIXTURE_FILES+LAUNCHERS

def inside(base,path):
    base=base.resolve();resolved=path.resolve()
    if resolved!=base and base not in resolved.parents:raise ValueError('path escapes M5 sandbox')
    # A symlink can later be repointed; reject every existing component, not just its target.
    cursor=path
    while cursor!=cursor.parent:
        if cursor.is_symlink():raise ValueError('symlink in M5 sandbox path')
        if cursor==base:break
        cursor=cursor.parent
    return resolved

def safe_entry(name):
    path=PurePosixPath(name)
    if not name or path.is_absolute() or '..' in path.parts or '\\' in name or ':' in name:raise ValueError('unsafe kit entry')
    if any(part.startswith('.') or part in ('token','profile','settings.json','settings.last-good.json') for part in path.parts):raise ValueError('profile/credential entry not allowed')
    return name

def inspect(root,require_ready=True):
    required=REQUIRED+(['work/prepared/software.json'] if require_ready else [])
    missing=[name for name in required if not (root/name).is_file()]
    errors=[]
    for item in root.rglob('*'):
        try:
            inside(root,item);safe_entry(item.relative_to(root).as_posix())
        except ValueError as error:errors.append(str(error))
    if not missing and not errors:
        inventory=json.loads((root/'inventory.json').read_text())
        if set(inventory)!=set(p.relative_to(root).as_posix() for p in root.rglob('*') if p.is_file() and p.name!='inventory.json'):errors.append('kit inventory differs')
        for name,digest in inventory.items():
            safe_entry(name)
            if hashlib.sha256((root/name).read_bytes()).hexdigest()!=digest:errors.append('kit hash mismatch: '+name)
        try:
            head=(root/'VERSION').read_text().strip()
            if len(head)!=40 or any(c not in '0123456789abcdef' for c in head):errors.append('invalid head stamp')
            scenarios=json.loads((root/'fixtures/designed/acceptance/scenarios.json').read_text())
            if require_ready and scenarios.get('ready') is not True:errors.append('authoring scenarios not integrated')
            if require_ready and not errors:
                try:
                    from evidence import obj,require_complete
                    if 'work/prepared/software.json' not in inventory:raise ValueError('software summary not inventory covered')
                    software=obj(root,'work/prepared/software.json')
                    if software['head']!=head:raise ValueError('software summary head differs from VERSION')
                    require_complete(software['rows'],head)
                except (ValueError,OSError,KeyError,TypeError,AttributeError) as error:errors.append('invalid software readiness: '+str(error))
        except (ValueError,OSError):errors.append('invalid identity/scenario manifest')
    return dict(verdict='FAIL' if missing or errors else 'PASS',missing=missing,errors=errors,
                evidence='inventory/software integration only, not physical M2/NDI/authoring acceptance' if require_ready else 'inventory-only, not M2/NDI/authoring acceptance')

def source_readiness(root) -> dict[str,Any]:
    missing=[name for name in BUILD_PRODUCTS if not (root/name).is_file() or (root/name).is_symlink()]
    blocks=[];recordings=False
    try:
        manifest=json.loads((root/'fixtures/designed/acceptance/scenarios.json').read_text())
        recordings=manifest.get('recordingsIntegrated') is True
        if manifest.get('ready') is not True:
            blocks=['receiver pipeline incomplete' if recordings else 'authoring scenarios not integrated']+list(manifest.get('pending',[]))
    except FileNotFoundError:blocks=['scenario manifest missing']
    except (OSError,ValueError,AttributeError):blocks=['scenario manifest invalid']
    return dict(verdict='FAIL' if missing or blocks else 'PASS',missingBuildProducts=missing,
                integrationBlocks=blocks,recordingsIntegrated=recordings,evidence='source inventory and declared integration only; not preview/authoring qualification')

def check_runtime(root):
    try:
        checked=subprocess.run(['node',str(root/'scripts/m5/runtime-gate.mjs')],cwd=root,
                               text=True,capture_output=True,timeout=30)
        if checked.returncode:return dict(verdict='FAIL',reason=(checked.stderr or checked.stdout)[-4096:].strip())
        proof=json.loads(checked.stdout)
        if not isinstance(proof,dict) or proof.get('playable') is not True:raise ValueError('no playable runtime proof')
        return dict(verdict='PASS',proof=proof,evidence='canonical source/output verifier, not rendered pixels')
    except (OSError,ValueError,subprocess.SubprocessError) as error:return dict(verdict='FAIL',reason=str(error))

def cadence_diagnostic_row():
    return dict(status='PENDING',owner='Caleb',gate=False,measurements=None,
                reason='diagnostic only: F6 hook identity/paint trace and ordinary raw FILL hash changes per phase; no timing threshold, qualification verdict or cause attribution')

def dry_run(root,stage=None,runtime_checker=check_runtime):
    if stage is None:
        head=subprocess.check_output(['git','-C',str(root),'rev-parse','HEAD'],text=True).strip()
        if len(head)!=40 or any(c not in '0123456789abcdef' for c in head):raise ValueError('invalid source head')
        stage=root/'target/kit'/('m5-'+head)
    source=source_readiness(root)
    inventory=inspect(stage,require_ready=not source['integrationBlocks']);runtime=runtime_checker(root)
    def row(status,owner,reason):return dict(status=status,owner=owner,reason=reason)
    producer_reason='exact-head built/packaged hashes, nonempty unit and lossless controls with all-eight natural receipts required; source inventory is not proof'
    readiness={
        'sourceBuildProducts':row('FAIL' if source['missingBuildProducts'] else 'PASS','K',
                                  'missing: '+', '.join(source['missingBuildProducts']) if source['missingBuildProducts'] else 'release binaries, CEF bundle and exact R test executables exist'),
        'canonicalRuntime':row(runtime['verdict'],'R','canonical source/output verifier; not pixel qualification'),
        'candidateInventory':row(inventory['verdict'] if stage.exists() else 'PENDING','K',
                                 'exact-head candidate files and hashes' if stage.exists() else 'candidate has not been assembled'),
        'authoringIntegration':row('PASS' if source['recordingsIntegrated'] else 'PENDING','K','compiled F1-F7, linked-F4 and behaviour controls integrated; native physical execution is separate' if source['recordingsIntegrated'] else '; '.join(source['integrationBlocks'])),
        'previewCapture':row('PENDING','E','playing-at-nonzero capture/restore needs E r9 and fresh integrated evidence; not inferred from a compiled binary'),
        'nativeTransfer':row('PENDING','Caleb','required M2 Cancel/Folder/ZIP/repeat/Reveal plus live API/output no-hang run; RUN-M5-NATIVE.command'),
        'ndiF1F7':row('PENDING','Caleb','physical M2 NDI receiver/reference comparison; receiverPreparation must be resolved first'),
        'recoveryOnM2':row('PENDING','Caleb','real R targets are built, not run or qualified on the M2 by inventory'),
        'cadenceDiagnosticOnM2':cadence_diagnostic_row(),
        'coLoadObserver':row('PASS' if all((root/'scripts/m5'/name).is_file() for name in ('observer.py','coload_runner.py')) else 'PENDING','K','observer/launcher source inventory only; sampled replacement scope ADR0169, not live qualification'),
        'coLoadReceiver':row('PENDING','K',producer_reason),
        'coLoadOnM2':row('PENDING','Caleb','blocked on coLoadReceiver, then measured M2 noComms/RSS/oracle qualification; no observer path prompt'),
        'thirdPartyF7':row('PENDING','K','real UI-authored F7 package and pinned ograf-server smoke required'),
        'apiExports':row('PENDING','K','exact-head real Edit API exports and native references required'),
        'receiverPreparation':row('PENDING','K',producer_reason),
        'identityRegistry':row('PENDING','K','fresh actual authoring receipts and R-schema-validated registry required'),
        'nativeAuthoringAndBehaviours':row('PENDING','Caleb','scripted native F1-F7, linked-F4 and seven behaviour cases; no Studio picker probe'),
        'reviewAndStaging':row('STOP','franky','parent review/staging authorization pending; physical Caleb rows remain unqualified; no install/merge/release claimed'),
    }
    from evidence import require_complete,software_rows
    software={};head=None
    try:
        head=subprocess.check_output(['git','-C',str(root),'rev-parse','HEAD'],text=True,stderr=subprocess.DEVNULL).strip()
        software=software_rows(root,head);readiness.update(software)
    except subprocess.CalledProcessError:pass # Logic-only unit fixture is not a source checkout.
    try:
        require_complete(software,head)
        readiness['softwareIntegration']=row('PASS','K','all six exact-head software receipt rows PASS; not physical qualification')
    except ValueError as error:readiness['softwareIntegration']=row('FAIL','K',str(error))
    statuses=[r['status'] for r in readiness.values() if r.get('gate',True)]
    verdict='FAIL' if 'FAIL' in statuses else 'STOP' if 'STOP' in statuses else 'PENDING' if 'PENDING' in statuses else 'PASS'
    return dict(inventory,verdict=verdict,readiness=readiness,doubleClickOrder=DOUBLE_CLICK_ORDER,
                ndiFrontOrder=['runtime probe with exact found/searched path','actual Designed four-plane positive','existing receiver gate oraclePassed','all-eight natural NDI matrix with lossless prerequisites','cadence and physical diagnostics'],
                stage=str(stage),sourceReadiness=source,runtime=runtime)

def write_inventory(stage):
    inventory={}
    for path in sorted(stage.rglob('*')):
        if not path.is_file():continue
        inside(stage,path);name=safe_entry(path.relative_to(stage).as_posix())
        if name!='inventory.json':inventory[name]=hashlib.sha256(path.read_bytes()).hexdigest()
    (stage/'inventory.json').write_text(json.dumps(inventory,sort_keys=True,indent=2)+'\n')

def copy_coload_fixture(root,destination):
    """Approved ordinary A/B/ramp workload, copied as bytes; never a Designed substitute."""
    for name in COLOAD_FIXTURE_FILES:
        source=inside(root,root/name);target=inside(destination,destination/name)
        if not source.is_file():raise ValueError('missing co-load fixture asset: '+name)
        if target.exists():raise ValueError('co-load fixture destination already exists: '+name)
    for name in COLOAD_FIXTURE_FILES:
        target=destination/name;target.parent.mkdir(parents=True,exist_ok=True)
        shutil.copy2(root/name,target)

def package(stage,candidate=False):
    # Called only after xtask rebuilt the actual binaries, runtime and CEF bundle.
    if stage.exists():raise ValueError('kit stage must be new')
    sources=BUILD_PRODUCTS+COLOAD_FIXTURE_FILES+[
        'web/dist/host/renderer.html','web/dist/host/ograf-host.js','web/dist/designed/runtime.mjs',
        'web/dist/designed/runtime.sources.json','fixtures/designed/acceptance/scenarios.json',
        'scripts/lib/show-kit.py','web/shared/designed.ts','schemas/m5-identity-registry-v1.schema.json','fixtures/designed/fonts/Barlow-SemiBold.ttf','fixtures/designed/fonts/OFL-Barlow.txt']
    missing=[p for p in sources if not (ROOT/p).is_file()]
    if missing:raise ValueError('missing kit build dependencies: '+', '.join(missing))
    if not candidate and json.loads((ROOT/'fixtures/designed/acceptance/scenarios.json').read_text()).get('ready') is not True:raise ValueError('scenario integration is not ready; no archive produced')
    if subprocess.check_output(['git','-C',str(ROOT),'status','--porcelain'],text=True).strip():raise ValueError('source worktree is dirty; cannot stamp an archive with HEAD')
    head=subprocess.check_output(['git','-C',str(ROOT),'rev-parse','HEAD'],text=True).strip()
    from evidence import require_complete,software_rows
    software=software_rows(ROOT,head)
    if not candidate:require_complete(software,head)
    stage.mkdir(parents=True)
    profile=ROOT/'target/release'
    for name in ('noplayout-app','noplayout-engine','noplayout-output','noplayout-oracle','m5-judge'):
        destination=stage/'bin'/name;destination.parent.mkdir(exist_ok=True)
        shutil.copy2(profile/name,destination)
    shutil.copytree(profile/'noplayout-renderer.app',stage/'bin/noplayout-renderer.app',symlinks=False)
    for directory in ('host','designed'):shutil.copytree(ROOT/'web/dist'/directory,stage/'bin'/directory)
    for directory in ('scripts/m5','tests/third-party/ograf-server','fixtures/designed/acceptance','fixtures/basketball-ograf-package'):
        shutil.copytree(ROOT/directory,stage/directory,ignore=shutil.ignore_patterns('__pycache__','*.pyc','test_*'))
    copy_coload_fixture(ROOT,stage)
    for name in ('scripts/lib/show-kit.py','web/shared/designed.ts','schemas/m5-identity-registry-v1.schema.json','fixtures/designed/fonts/Barlow-SemiBold.ttf','fixtures/designed/fonts/OFL-Barlow.txt'):
        destination=stage/name;destination.parent.mkdir(parents=True,exist_ok=True);shutil.copy2(ROOT/name,destination)
    for name in LAUNCHERS:
        shutil.copy2(ROOT/'scripts/kit'/name,stage/name);(stage/name).chmod(0o755)
    shutil.copy2(ROOT/'scripts/m5/README.md',stage/'README.md')
    (stage/'VERSION').write_text(head+'\n')
    cadence_source=ROOT/'target/m5-evidence'/head/'cadence.json'
    from evidence import read
    studio=json.loads(read(cadence_source.parent,'cadence.json')) if cadence_source.is_file() else None
    if studio is not None and studio.get('head')!=head:raise ValueError('cadence evidence belongs to another head')
    (stage/'cadence-diagnostic.json').write_text(json.dumps(dict(head=head,gate=False,causeAttributed=False,studio=studio,physicalM2=cadence_diagnostic_row()),indent=2)+'\n')
    # R supplies these actual executable tests; never infer a pass from their absence.
    for name in ('cef_designed_protocol','designed_recovery','m5_capture_pair','m5_ndi_transport','m5_coload_transport'):
        destination=stage/'bin/tests'/name;destination.parent.mkdir(exist_ok=True)
        shutil.copy2(ROOT/'target/m5-tests'/name,destination)
    recovery=stage/'bin/recovery/noplayout-engine';recovery.parent.mkdir()
    shutil.copy2(ROOT/'target/m5-tests/noplayout-engine-recovery',recovery)
    if software:
        destination=stage/'work/prepared';destination.mkdir(parents=True)
        (destination/'software.json').write_text(json.dumps(dict(head=head,rows=software),indent=2)+'\n')
        if software.get('apiExports',{}).get('status')=='PASS':
            source=ROOT/'target/m5-evidence'/head/'api'
            for name in ('identity-registry.json','identity-registry-receipt.json'):
                shutil.copy2(source/name,destination/name)
            for fixture in ('F1','F2','F3','F4','F5','F6','F7','F4-linked'):
                target=destination/fixture;target.mkdir()
                for name in ('export.zip','receipt.json','references.json','readback.json'):
                    shutil.copy2(source/fixture/name,target/name)
                shutil.copytree(source/fixture/'refs',target/'refs')
                if fixture=='F7':shutil.copy2(source/fixture/'F7-expectations.json',target/'F7-expectations.json')
            if (source/'document-seed').is_dir():shutil.copytree(source/'document-seed',destination/'document-seed')
    write_inventory(stage)
    result=inspect(stage,require_ready=not candidate)
    if result['verdict']!='PASS':raise ValueError(json.dumps(result))
    if candidate:
        return dict(verdict='PENDING',owner='franky',head=head,inventory=result,
                    reason='unqualified local candidate only; review before staging, physical M2 acceptance still required; no archive produced')
    archive=stage.with_suffix('.tar.gz')
    with tarfile.open(archive,'w:gz') as out:out.add(stage,arcname='noplayout-kit-m5')
    return dict(result,archive=archive.name,archiveSha256=hashlib.sha256(archive.read_bytes()).hexdigest(),head=head)

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    sub=parser.add_subparsers(dest='op',required=True)
    dry=sub.add_parser('dry-run');dry.add_argument('--stage',type=Path)
    pack=sub.add_parser('package');pack.add_argument('--stage',type=Path,required=True);pack.add_argument('--candidate',action='store_true')
    install=sub.add_parser('install');install.add_argument('source',type=Path);install.add_argument('--candidate',action='store_true')
    launch=sub.add_parser('launch');launch.add_argument('mode',choices=['author','ndi','recovery','coload','thirdparty','native-transfer'])
    args=parser.parse_args()
    if args.op=='dry-run':result=dry_run(ROOT,args.stage)
    elif args.op=='package':result=package(args.stage,args.candidate)
    elif args.op=='install':
        result=inspect(args.source,require_ready=not args.candidate)
        if result['verdict']!='PASS':raise ValueError('incomplete kit refused')
        inside(INSTALL,INSTALL)
        if INSTALL.exists():raise ValueError('M5 folder already exists; no overwrite or live-profile fallback')
        shutil.copytree(args.source,INSTALL,symlinks=False)
        result=inspect(INSTALL,require_ready=not args.candidate)
        if args.candidate and result['verdict']=='PASS':result=dict(verdict='PENDING',owner='Caleb',inventory=result,reason='candidate installed; physical acceptance not yet exercised')
    else:
        if ROOT!=inside(INSTALL,INSTALL):raise ValueError('launch only from the fixed installed M5 sandbox')
        result=inspect(INSTALL,require_ready=args.mode!='native-transfer')
        if result['verdict']!='PASS':raise ValueError('kit failed inventory checks')
        # Runner owns isolated profile/results, refuses missing compiled scenario/evidence.
        return subprocess.call([sys.executable,str(INSTALL/'scripts/m5/run.py'),args.mode],
                               cwd=INSTALL,env={k:v for k,v in os.environ.items() if not k.startswith('NOPLAYOUT_')})
    print(json.dumps(result,indent=2));return 0 if result['verdict'] in ('PASS','PENDING') else 1
if __name__=='__main__':
    try:sys.exit(main())
    except (ValueError,OSError,subprocess.SubprocessError) as error:
        print('M5 kit FAIL: '+str(error),file=sys.stderr);sys.exit(1)

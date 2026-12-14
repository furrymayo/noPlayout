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

ROOT=Path(__file__).resolve().parents[2]
INSTALL=Path('/Users')/'Shared'/'noplayout-kit-m5'
LAUNCHERS=['RUN-M5-'+name+'.command' for name in ('AUTHOR','NDI','RECOVERY','COLOAD','THIRDPARTY')]
BUILD_PRODUCTS=['target/release/'+name for name in ('noplayout-app','noplayout-engine','noplayout-output','noplayout-oracle','m5-judge')]+[
    'target/release/noplayout-renderer.app/Contents/MacOS/noplayout-renderer',
    'target/m5-tests/cef_designed_protocol','target/m5-tests/designed_recovery']
REQUIRED=['bin/noplayout-app','bin/noplayout-engine','bin/noplayout-output','bin/noplayout-oracle','bin/m5-judge',
          'bin/host/renderer.html','bin/host/ograf-host.js','bin/designed/runtime.mjs',
          'bin/designed/runtime.sources.json','bin/noplayout-renderer.app/Contents/MacOS/noplayout-renderer',
          'bin/tests/cef_designed_protocol','bin/tests/designed_recovery',
          'scripts/m5/kit.py','scripts/m5/co-load.py','scripts/m5/run.py',
          'scripts/m5/export-check.mjs','scripts/lib/show-kit.py','web/shared/designed.ts',
          'fixtures/designed/acceptance/inputs/image-a.png','fixtures/designed/acceptance/inputs/image-b.png',
          'tests/third-party/ograf-server/smoke.mjs','tests/third-party/ograf-server/Dockerfile',
          'fixtures/designed/acceptance/scenarios.json','VERSION','inventory.json']+LAUNCHERS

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

def inspect(root):
    missing=[name for name in REQUIRED if not (root/name).is_file()]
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
            if scenarios.get('ready') is not True:errors.append('authoring scenarios not integrated')
        except (ValueError,OSError):errors.append('invalid identity/scenario manifest')
    return dict(verdict='FAIL' if missing or errors else 'PASS',missing=missing,errors=errors,
                evidence='inventory-only, not M2/NDI/authoring acceptance')

def source_readiness(root):
    missing=[name for name in BUILD_PRODUCTS if not (root/name).is_file() or (root/name).is_symlink()]
    blocks=[]
    try:
        manifest=json.loads((root/'fixtures/designed/acceptance/scenarios.json').read_text())
        if manifest.get('ready') is not True:
            blocks=['authoring scenarios not integrated']+list(manifest.get('pending',[]))
    except FileNotFoundError:blocks=['scenario manifest missing']
    except (OSError,ValueError,AttributeError):blocks=['scenario manifest invalid']
    return dict(verdict='FAIL' if missing or blocks else 'PASS',missingBuildProducts=missing,
                integrationBlocks=blocks,evidence='source inventory and declared integration only; not preview/authoring qualification')

def check_runtime(root):
    try:
        checked=subprocess.run(['node',str(root/'scripts/m5/runtime-gate.mjs')],cwd=root,
                               text=True,capture_output=True,timeout=30)
        if checked.returncode:return dict(verdict='FAIL',reason=(checked.stderr or checked.stdout)[-4096:].strip())
        proof=json.loads(checked.stdout)
        if not isinstance(proof,dict) or proof.get('playable') is not True:raise ValueError('no playable runtime proof')
        return dict(verdict='PASS',proof=proof,evidence='canonical source/output verifier, not rendered pixels')
    except (OSError,ValueError,subprocess.SubprocessError) as error:return dict(verdict='FAIL',reason=str(error))

def dry_run(root,stage=None,runtime_checker=check_runtime):
    if stage is None:
        head=subprocess.check_output(['git','-C',str(root),'rev-parse','HEAD'],text=True).strip()
        if len(head)!=40 or any(c not in '0123456789abcdef' for c in head):raise ValueError('invalid source head')
        stage=root/'target/kit'/('m5-'+head)
    inventory=inspect(stage);source=source_readiness(root);runtime=runtime_checker(root)
    return dict(inventory,verdict='PASS' if all(row['verdict']=='PASS' for row in (inventory,source,runtime)) else 'FAIL',
                stage=str(stage),sourceReadiness=source,runtime=runtime)

def write_inventory(stage):
    inventory={}
    for path in sorted(stage.rglob('*')):
        if not path.is_file():continue
        inside(stage,path);name=safe_entry(path.relative_to(stage).as_posix())
        if name!='inventory.json':inventory[name]=hashlib.sha256(path.read_bytes()).hexdigest()
    (stage/'inventory.json').write_text(json.dumps(inventory,sort_keys=True,indent=2)+'\n')

def package(stage):
    # Called only after xtask rebuilt the actual binaries, runtime and CEF bundle.
    if stage.exists():raise ValueError('kit stage must be new')
    sources=BUILD_PRODUCTS+[
        'web/dist/host/renderer.html','web/dist/host/ograf-host.js','web/dist/designed/runtime.mjs',
        'web/dist/designed/runtime.sources.json','fixtures/designed/acceptance/scenarios.json',
        'scripts/lib/show-kit.py','web/shared/designed.ts']
    missing=[p for p in sources if not (ROOT/p).is_file()]
    if missing:raise ValueError('missing kit build dependencies: '+', '.join(missing))
    if json.loads((ROOT/'fixtures/designed/acceptance/scenarios.json').read_text()).get('ready') is not True:raise ValueError('scenario integration is not ready; no archive produced')
    if subprocess.check_output(['git','-C',str(ROOT),'status','--porcelain'],text=True).strip():raise ValueError('source worktree is dirty; cannot stamp an archive with HEAD')
    stage.mkdir(parents=True)
    profile=ROOT/'target/release'
    for name in ('noplayout-app','noplayout-engine','noplayout-output','noplayout-oracle','m5-judge'):
        destination=stage/'bin'/name;destination.parent.mkdir(exist_ok=True)
        shutil.copy2(profile/name,destination)
    shutil.copytree(profile/'noplayout-renderer.app',stage/'bin/noplayout-renderer.app',symlinks=False)
    for directory in ('host','designed'):shutil.copytree(ROOT/'web/dist'/directory,stage/'bin'/directory)
    for directory in ('scripts/m5','tests/third-party/ograf-server','fixtures/designed/acceptance'):
        shutil.copytree(ROOT/directory,stage/directory,ignore=shutil.ignore_patterns('__pycache__','*.pyc','test_*'))
    for name in ('scripts/lib/show-kit.py','web/shared/designed.ts'):
        destination=stage/name;destination.parent.mkdir(parents=True,exist_ok=True);shutil.copy2(ROOT/name,destination)
    for name in LAUNCHERS:
        shutil.copy2(ROOT/'scripts/kit'/name,stage/name);(stage/name).chmod(0o755)
    shutil.copy2(ROOT/'scripts/m5/README.md',stage/'README.md')
    head=subprocess.check_output(['git','-C',str(ROOT),'rev-parse','HEAD'],text=True).strip()
    (stage/'VERSION').write_text(head+'\n')
    # R supplies these actual executable tests; never infer a pass from their absence.
    for name in ('cef_designed_protocol','designed_recovery'):
        destination=stage/'bin/tests'/name;destination.parent.mkdir(exist_ok=True)
        shutil.copy2(ROOT/'target/m5-tests'/name,destination)
    write_inventory(stage)
    result=inspect(stage)
    if result['verdict']!='PASS':raise ValueError(json.dumps(result))
    archive=stage.with_suffix('.tar.gz')
    with tarfile.open(archive,'w:gz') as out:out.add(stage,arcname='noplayout-kit-m5')
    return dict(result,archive=archive.name,archiveSha256=hashlib.sha256(archive.read_bytes()).hexdigest(),head=head)

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    sub=parser.add_subparsers(dest='op',required=True)
    dry=sub.add_parser('dry-run');dry.add_argument('--stage',type=Path)
    pack=sub.add_parser('package');pack.add_argument('--stage',type=Path,required=True)
    install=sub.add_parser('install');install.add_argument('source',type=Path)
    launch=sub.add_parser('launch');launch.add_argument('mode',choices=['author','ndi','recovery','coload','thirdparty'])
    args=parser.parse_args()
    if args.op=='dry-run':result=dry_run(ROOT,args.stage)
    elif args.op=='package':result=package(args.stage)
    elif args.op=='install':
        result=inspect(args.source)
        if result['verdict']!='PASS':raise ValueError('incomplete kit refused')
        inside(INSTALL,INSTALL)
        if INSTALL.exists():raise ValueError('M5 folder already exists; no overwrite or live-profile fallback')
        shutil.copytree(args.source,INSTALL,symlinks=False)
        result=inspect(INSTALL)
    else:
        if ROOT!=inside(INSTALL,INSTALL):raise ValueError('launch only from the fixed installed M5 sandbox')
        result=inspect(INSTALL)
        if result['verdict']!='PASS':raise ValueError('kit failed inventory checks')
        # Runner owns isolated profile/results, refuses missing compiled scenario/evidence.
        return subprocess.call([sys.executable,str(INSTALL/'scripts/m5/run.py'),args.mode],
                               cwd=INSTALL,env={k:v for k,v in os.environ.items() if not k.startswith('NOPLAYOUT_')})
    print(json.dumps(result,indent=2));return 0 if result['verdict']=='PASS' else 1
if __name__=='__main__':
    try:sys.exit(main())
    except (ValueError,OSError,subprocess.SubprocessError) as error:
        print('M5 kit FAIL: '+str(error),file=sys.stderr);sys.exit(1)

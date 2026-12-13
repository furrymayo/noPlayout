#!/usr/bin/env python3
"""Run isolated M5 checks. Missing upstream authoring/captures fail, never become passes."""
import datetime
import json
import os
from pathlib import Path
import subprocess
import sys

ROOT=Path(__file__).resolve().parents[2]

def main():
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
            result=subprocess.run(argv,env=env,cwd=ROOT,stdout=log,stderr=subprocess.STDOUT,timeout=2100 if mode=='coload' else 600)
        report['checks'].append(dict(command=Path(argv[0]).name,exitCode=result.returncode))
        if result.returncode:raise ValueError('A required M5 operation failed; retained its log.')
    try:
        if mode=='recovery':
            for name in ('cef_designed_protocol','designed_recovery'):
                call([str(ROOT/'bin/tests'/name),'--ignored','--test-threads=1','--nocapture'])
            # Executables must separately publish nonempty exercised-case receipts; Rust
            # test exit0 with zero selected cases is not recovery proof.
            receipts=list(profile.glob('m5-recovery-*.json'))
            if not receipts:raise ValueError('R executable emitted no exercised-case receipt.')
            for path in receipts:
                receipt=json.loads(path.read_text())
                if receipt.get('head')!=report['head'] or not receipt.get('cases') or any(c.get('verdict')!='PASS' for c in receipt['cases']):raise ValueError('Recovery receipt missing, stale or failed.')
        elif mode=='ndi':
            for fixture in range(1,8):
                capture=ROOT/'work/captures'/('F'+str(fixture))
                call([str(ROOT/'bin/m5-judge'),str(capture)])
        elif mode=='author':
            # TODO(M5-K): full compiled F1-F7 registry waits on actual New/transfer selectors
            # and approved native picker bridge, see STATUS.md. Never API-author a fixture.
            call([str(ROOT/'bin/noplayout-app'),'--m5-bootstrap'])
            raise ValueError('Shell bootstrap exercised; full F1-F7 authoring registry is not integrated.')
        elif mode=='coload':
            print('Leave noComms and both playout channels running. Supply its process id and the sanitized observer executable.')
            pid=str(int(input('noComms PID: ')));observer=Path(input('Observer executable: ')).resolve()
            call([sys.executable,str(ROOT/'scripts/m5/co-load.py'),'--output',str(result_dir/'coload'),'--nocomms-pid',pid,'--observer',str(observer)])
        elif mode=='thirdparty':
            base=input('Local pinned ograf-server URL: ').strip()
            call(['node',str(ROOT/'tests/third-party/ograf-server/smoke.mjs'),base,str(ROOT/'work/exports/F7.zip'),str(ROOT/'work/exports/F7-expectations.json'),str(result_dir/'thirdparty')])
        else:raise ValueError('Unknown compiled M5 mode.')
        report['verdict']='PASS'
    except (ValueError,OSError,subprocess.SubprocessError) as error:report['reason']=str(error)
    (result_dir/'result.json').write_text(json.dumps(report,indent=2)+'\n')
    print('M5 '+mode+' '+report['verdict']);return 0 if report['verdict']=='PASS' else 1
if __name__=='__main__':sys.exit(main())

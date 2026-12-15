"""Kit-owned co-load launch/discovery; never adopt a live/default profile or stop noComms."""
import json
from pathlib import Path
import re
import sys
from observer import ProcessProbe, contained, holder, read_bytes, file_hash, decode, require, ObservationError

def nocomms_pid(rows,prompt=input):
    candidates=[p for p,row in rows.items() if Path(row['exe']).name=='nocommsd']
    if len(candidates)==1:
        process=candidates[0]
        require(prompt('Use detected noComms PID '+str(process)+'? [y/N] ').strip().lower() in ('y','yes'),'noComms confirmation cancelled')
        return process
    try:process=int(prompt('noComms PID (no unique safe name match): '))
    except ValueError:raise ObservationError('invalid noComms PID') from None
    require(process in candidates,'noComms PID does not identify nocommsd')
    return process

def active_profile(root,probe):
    base=contained(root,root/'work/profiles');rows=probe.snapshot();found=[]
    for path in base.rglob('engine.holder'):
        try:
            profile=contained(root,path.parent);process,_=holder(profile)
            if process not in rows:continue
            executable=contained(root,probe.executable(process))
            if executable!=root/'bin/noplayout-engine':continue
            inventory=decode(read_bytes(root/'inventory.json',16*1024*1024,'inventory'),'inventory')
            require(file_hash(executable)==inventory.get('bin/noplayout-engine'),'identity executable hash mismatch')
            found.append(profile)
        except ObservationError:continue
    require(len(found)==1,'missing or ambiguous running isolated kit engine profile')
    return found[0]

def run_coload(root,result_dir,run_id,call,prompt=input,probe=None):
    # TODO(M5-K): the independent receiver producer must populate receiver/<phase>.json
    # in this new run, bound to run/phase/source/rate/freshness (ADR0169). No fixture
    # sender or synthetic report is launched here; an absent producer is not a PASS.
    root=Path(root).resolve();result_dir=contained(root,result_dir)
    require(re.fullmatch(r'[A-Za-z0-9_-]{1,96}',run_id) is not None,'invalid co-load run id')
    (result_dir/'receiver').mkdir(exist_ok=False)
    probe=probe if probe is not None else ProcessProbe()
    profile=active_profile(root,probe);process=nocomms_pid(probe.snapshot(),prompt)
    config=result_dir/'observer.json'
    with config.open('x') as out:json.dump(dict(kit=str(root),profile=str(profile),output=str(result_dir),runId=run_id,
                                            stepLog=str(result_dir/'coload/runner-steps.jsonl')),out)
    call([sys.executable,str(root/'scripts/m5/co-load.py'),'--output',str(result_dir/'coload'),
          '--nocomms-pid',str(process),'--run-id',run_id,'--observer',sys.executable,str(root/'scripts/m5/observer.py'),
          '--config',str(config),'--stream'])

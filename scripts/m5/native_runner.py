"""M2-only native driver lifecycle and strict receipt aggregation."""
import json
from pathlib import Path
import shutil
import socket
from native import Audit,STEPS,destination,judge_interval

class Checkpoints:
    def __init__(self,profile,inputs,record):
        self.directory=profile/'m5-acceptance';self.seen=set();self.rows=[];self.record=record
        self.audit=Audit(inputs/'native-destination',self.retain)
    def retain(self,row):
        self.rows.append(row);self.record(dict(kind='checkpointAudit',**row))
        (self.directory/'native-audit.json').write_text(json.dumps(self.rows,indent=2)+'\n')
    def process(self,prompt):
        for request in sorted(self.directory.glob('native-check-*.json')):
            if request.name in self.seen:continue
            body={};confirmed=False
            try:
                if request.is_symlink() or request.stat().st_size>4096:raise ValueError('native checkpoint request refused')
                body=json.loads(request.read_text())
                if body.get('op')=='reveal' and prompt('Confirm Finder opened the indexed graphic and test graphics continued; Enter confirms, cancel fails: ').strip():raise ValueError('Finder not confirmed')
                confirmed=self.audit.check(body)
            except (ValueError,OSError,KeyError,IndexError) as error:self.retain(dict(step=body.get('op','unknown'),verdict='FAIL',reason=str(error)))
            response=request.with_suffix('.response');pending=response.with_suffix('.pending')
            with pending.open('x') as out:json.dump(dict(requestId=1,confirmed=confirmed),out)
            if response.exists():raise ValueError('native checkpoint response already exists')
            pending.rename(response);self.seen.add(request.name)

def run_native(root,profile,result_dir,env,runner,settings):
    staged=destination(root,profile.name);(staged/'native-destination').mkdir()
    (staged/'native-ready').write_text('Operator setup marker, not a graphic or result.\n')
    data=profile/'native-transfer';data.mkdir()
    with socket.socket() as reservation:
        reservation.bind(('',0));port=reservation.getsockname()[1]
    (data/'settings.json').write_text(json.dumps(settings(root/'scripts/lib/show-kit.py',port)))
    current=dict(env,NOPLAYOUT_DATA_DIR=str(data),NOPLAYOUT_M5_INPUTS=str(staged),NOPLAYOUT_ENGINE=str(root/'bin/noplayout-engine'))
    print('Native destination:',staged/'native-destination',flush=True)
    print('Use the packaged basketball test graphics via ordinary UI. Add two to the fresh rundown, select a saved graphic in Edit, then confirm setup.',flush=True)
    with (result_dir/'native-app.log').open('x') as log,(result_dir/'native-paths.jsonl').open('x') as paths:
        def record(row):paths.write(json.dumps(row)+'\n');paths.flush()
        code=runner([str(root/'bin/noplayout-app'),'--m5-scenario','native-transfer'],current,log,record)
    receipt=json.loads((data/'m5-acceptance/result.json').read_text())
    audit=json.loads((data/'m5-acceptance/native-audit.json').read_text())
    rows=[json.loads(line) for line in (data/'m5-acceptance/native-events.jsonl').read_text().splitlines()]
    shutil.copy2(data/'m5-acceptance/native-events.jsonl',result_dir/'native-events.jsonl')
    checks=[]
    for stage in ('baseline','cancel','folder','zip','exists','reveal'):
        starts=[r['atMs'] for r in rows if r['kind']==stage+'-start'];ends=[r['atMs'] for r in rows if r['kind']==stage+'-end']
        checked=judge_interval(rows,starts[0],ends[0],1000) if len(starts)==len(ends)==1 else dict(verdict='FAIL',reasons=['native interval boundaries missing'])
        checks.append(dict(step=stage,**checked))
    required_actions=['cancel','folder','zip','exists','reveal']
    if code or receipt.get('status')!='passed' or [r.get('step') for r in audit]!=list(STEPS) or any(r.get('verdict')!='PASS' for r in audit) or [r.get('step') for r in receipt.get('actions',[])]!=required_actions:
        checks.append(dict(step='native-controls-and-files',verdict='FAIL',reason='native app or inventory audit did not pass'))
    else:checks.append(dict(step='native-controls-and-files',verdict='PASS',audits=audit))
    if any(r.get('pickerPath',{}).get('path') not in ('system-events','manual') for r in receipt.get('actions',[]) if r.get('step')!='reveal'):checks.append(dict(step='sheet-paths',verdict='FAIL'))
    (result_dir/'native-summary.json').write_text(json.dumps(dict(checks=checks),indent=2)+'\n')
    return checks

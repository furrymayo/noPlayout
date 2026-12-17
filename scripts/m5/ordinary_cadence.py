#!/usr/bin/env python3
"""One declared ordinary F6 run: raw FILL content-change diagnostics, not a gate."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import signal
import subprocess
import time

from cadence import METHODS,fill_cadence
from receiver_adapter import engine,natural_request,positive_document,positive_entry,profile_path,write

ROOT=Path(__file__).resolve().parents[2]

def collect(binary,authored,seed,out):
    out.mkdir(parents=True,exist_ok=False)
    source=authored/'F6';receipt=json.loads((source/'receipt.json').read_text());archive=(source/'export.zip').read_bytes()
    document=positive_document('F6',receipt,archive)
    phases=[dict(id=s['id'],kind=s['kind'],request=natural_request(None if s['kind']=='out' else index),durationMs=s['durationMs']) for index,s in enumerate(document['segments'])]
    head=subprocess.check_output(['git','rev-parse','HEAD'],cwd=ROOT,text=True).strip()
    plan=dict(head=head,fixture='F6',sourceExportSha256=hashlib.sha256(archive).hexdigest(),engineSha256=hashlib.sha256(binary.read_bytes()).hexdigest(),ordinary=True,identityEnabled=False,phases=phases,methods=METHODS,gate=False,causeAttributed=False,resamplingAllowed=False)
    write(out/'plan.json',plan) # frozen before process/capture
    gate=out/'capture-start';dispatches=[];pid=None;error=None;rows=[];received=None
    def interrupted(sig,frame):
        nonlocal received
        if received is None:
            received=sig
            raise InterruptedError('owned ordinary cadence stage interrupted: '+str(sig))
    previous={sig:signal.signal(sig,interrupted) for sig in (signal.SIGTERM,signal.SIGINT,signal.SIGHUP)}
    try:
        with engine(binary,profile_path('F6'),authored/'identity-registry.json',out,seed,identity_enabled=False) as (client,ctl):
            pid=client.request('ordinaryCadenceIdentity','GET','/api/v1/health')['engine']['pid']
            imported=ctl('import',source/'export.zip');loaded=ctl('load','10',imported['manifestUrl'])
            write(out/'load-receipt.json',loaded)
            if loaded['result']['statusCode']!=200:raise ValueError('ordinary F6 load refused')
            gate.touch()
            try:
                for phase in phases:
                    response=ctl.request(phase['request']);sender=dict(entryMode='natural',request=phase['request'],response=response)
                    positive_entry(sender);dispatches.append(dict(phase=phase['id'],sender=sender))
                    write(out/('sender-'+phase['id']+'.json'),sender)
            finally:gate.unlink(missing_ok=True)
            # Same existing 10s complete-raw-write bound used by the capture
            # bridge, not a product deadline or a cadence/pixel tolerance.
            end=time.monotonic()+10
            while True:
                indices=list((out/'dump').rglob('fill.jsonl'))
                complete=False
                if len(indices)==1:
                    text=indices[0].read_text();last=text.rfind('\n')
                    records=[json.loads(line) for line in text[:last].splitlines()] if last>=0 else []
                    complete=text.endswith('\n') and bool(records) and all((indices[0].parent/'fill'/f"{r['k']:08}.raw").is_file() and (indices[0].parent/'fill'/f"{r['k']:08}.raw").stat().st_size==r['width']*r['height']*r['bpp'] for r in records)
                if complete:break
                if time.monotonic()>=end:raise ValueError('ordinary raw writes incomplete within existing 10s bridge bound')
                time.sleep(.002)
    except BaseException as exc:
        error=type(exc).__name__+': '+str(exc)
    finally:
        gate.unlink(missing_ok=True)
        for sig,handler in previous.items():signal.signal(sig,handler)
    # Hash after process cleanup: no live hash-computation load is added. Raw
    # capture I/O still existed; differences from the hook method are explicit.
    indices=list((out/'dump').rglob('fill.jsonl'))
    if len(indices)==1:
        index=indices[0];base=index.parent
        with (out/'fill-hashes.jsonl').open('x') as log:
            for line in index.read_text().splitlines():
                meta=json.loads(line);raw=base/'fill'/f"{meta['k']:08}.raw"
                if not raw.is_file():raise ValueError('ordinary diagnostic raw FILL missing; no synthetic replacement')
                data=raw.read_bytes()
                if meta['bpp']!=4 or len(data)!=meta['width']*meta['height']*meta['bpp']:raise ValueError('ordinary diagnostic raw FILL incomplete')
                row=dict(k=meta['k'],tc=meta['tc'],fillSha256=hashlib.sha256(data).hexdigest(),raw=str(raw.relative_to(out)))
                rows.append(row);log.write(json.dumps(row)+'\n')
    else:error=error or 'ordinary output index missing or ambiguous'
    epochs={d['sender']['response']['dispatched']['slot']['epoch'] for d in dispatches}
    metrics=[]
    for n,entry in enumerate(dispatches):
        start=entry['sender']['response']['dispatched']['slot']['k']
        end=dispatches[n+1]['sender']['response']['dispatched']['slot']['k'] if n+1<len(dispatches) else None
        selected=[r for r in rows if r['k']>=start and (end is None or r['k']<end)]
        metric=fill_cadence(selected)
        metric.update(phase=entry['phase'],startSlot=start,endSlotExclusive=end,phaseAssignment='actual natural dispatch slot windows; not decoded pixel identity')
        metrics.append(metric)
    cleanup=False
    if pid is not None:
        try:os.killpg(pid,0)
        except ProcessLookupError:cleanup=True
        except PermissionError:pass
    complete=error is None and len(dispatches)==len(phases) and len(epochs)==1 and cleanup and all(m['status']=='RECORDED' for m in metrics)
    result=dict(plan,status='RECORDED' if complete else 'INCOMPLETE',phases=metrics,captureError=error,epochsConsistent=len(epochs)==1,ownedProcessGroup=pid,ownedCleanupVerified=cleanup,observedSlots=len(rows),fillHashTraceSha256=hashlib.sha256((out/'fill-hashes.jsonl').read_bytes()).hexdigest() if (out/'fill-hashes.jsonl').exists() else None,pixelJudged=False,qualification=False)
    write(out/'result.json',result)
    return result

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--binary',type=Path,required=True);p.add_argument('--authored',type=Path,required=True);p.add_argument('--seed',type=Path,required=True);p.add_argument('--output',type=Path,required=True);a=p.parse_args()
    result=collect(a.binary,a.authored,a.seed,a.output);print(json.dumps(result,indent=2));return 0 if result['status']=='RECORDED' else 1
if __name__=='__main__':raise SystemExit(main())

#!/usr/bin/env python3
"""All-eight certified NDI matrix after the unchanged first-F1 front lane.
No generated pixels, alternate sample, runtime override, or installed Cargo build.
"""
import argparse,json,shutil,subprocess,time,uuid
from pathlib import Path
import receiver_adapter as adapter
from capture_storage import atomic_json,check_disk,STEP_MIN_FREE
from ndi_front import owned_transport,normalize,native_prepare

FIXTURES=('F4','F1','F2','F3','F5','F6','F7','F4-linked')


def phases(fixture,document):return adapter.phase_plans(fixture,document)


def wait_candidates(child,receiver,samples):
    expected=[sample['decoded'] for sample in samples]
    if not expected:raise ValueError('empty program selection cannot qualify NDI')
    deadline=time.monotonic()+10
    while True:
        path=receiver/'candidates-ready.json'
        if path.is_file():
            receipt=json.loads(path.read_text())
            if receipt.get('verdict')!='CAPTURED_NOT_JUDGED' or receipt.get('selected')!=expected:raise ValueError('NDI candidates differ from the original selected program identities')
            return
        if child.poll() is not None:raise ValueError('NDI receiver closed without all first exact identity/time KEY pairs')
        if time.monotonic()>=deadline:raise ValueError('NDI exact identity/time candidate or first KEY missing within existing 10s pair bound')
        time.sleep(.005)


def compare(ndi_executable,pair_executable,judge_executable,case,sample,expected,editor_action):
    # Each sample directory is create-new; normalization selects the FIRST exact
    # identity/time candidate and refuses its absent KEY rather than another FILL.
    native_prepare(pair_executable,sample)
    ndi=normalize(ndi_executable,case/'program-receiver',sample/'ndi-normalized',expected)
    check_disk(case,STEP_MIN_FREE);adapter.quiet();go=sample/'reference-go';source='NOPLAYOUT M5 '+uuid.uuid4().hex
    with owned_transport(ndi_executable,sample/'reference-sender','reference',source=source,go=str(go),programFill=str(sample/'program.fill'),programKey=str(sample/'program.key')):
        with owned_transport(ndi_executable,sample/'reference-receiver','receive',source=source,fixture=expected['fixture'],revision=expected['revision'],segment=expected['segment'],exactTimeUs=expected['timeUs']):
            go.touch(exist_ok=False);deadline=time.monotonic()+10
            while time.monotonic()<deadline:
                index=sample/'reference-receiver/frames.jsonl'
                # Only complete published JSONL records; no partial-line repair.
                raw=index.read_bytes() if index.is_file() else b''
                rows=[json.loads(line) for line in raw[:raw.rfind(b'\n')+1].splitlines()]
                if any(f['plane']=='FILL' and k['plane']=='KEY' and f['timecode']==k['timecode'] for f in rows for k in rows):break
                time.sleep(.05)
            else:raise ValueError('reference exact-timecode pair absent within original 10s bound')
    reference=normalize(ndi_executable,sample/'reference-receiver',sample/'reference-normalized',expected)
    judge=sample/'four-plane';judge.mkdir(exist_ok=False)
    for name,path in [('editor',sample/'editor.bgra'),('program',sample/'program.bgra'),('ndi',ndi),('reference',reference)]:shutil.copy2(path,judge/(name+'.bgra'))
    atomic_json(judge/'sample.json',dict(width=1920,height=1080,rateNum=60000,rateDen=1001,targetUs=expected['timeUs'],expected=expected,expectedEditorAction=editor_action,encoding='premultiplied-bgra8',**{n:n+'.bgra' for n in ('editor','program','ndi','reference')}))
    adapter.quiet()
    process=subprocess.run([str(judge_executable),str(judge)],capture_output=True,text=True)
    (judge/'judge.log').write_text(process.stdout+process.stderr)
    report=json.loads(process.stdout);atomic_json(judge/'result.json',report)
    if process.returncode or report['verdict']!='PASS':raise ValueError('four-plane matrix refused; original first sample retained')
    return report


def run(authored,seed,hook,pair_executable,ndi_executable,judge_executable,out,bundle=None):
    from capture_series import certified_cases,run_cases
    return run_cases(authored,seed,hook,pair_executable,out,certified_cases(authored,FIXTURES,phases),bundle=bundle,ndi_executable=ndi_executable,judge_executable=judge_executable)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    for key in ('authored','seed','hook','pair-executable','ndi-executable','judge-executable','output'):p.add_argument('--'+key,type=Path,required=True)
    args=p.parse_args();args.output.mkdir(parents=True,exist_ok=False)
    # Standalone use still performs the runtime and first-F1 gates FIRST.
    from ndi_front import run_front
    root=Path(__file__).resolve().parents[2]
    front=run_front(root,args.output/'front',args.authored,args.seed,args.hook,args.pair_executable,args.ndi_executable)
    if any(row['status']!='PASS' for row in front.values()):raise ValueError('NDI front refused; matrix not started')
    out=args.output/'matrix';out.mkdir();run(args.authored,args.seed,args.hook,args.pair_executable,args.ndi_executable,args.judge_executable,out)

if __name__=='__main__':main()

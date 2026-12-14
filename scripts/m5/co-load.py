#!/usr/bin/env python3
"""M5 co-load evidence, Python3.9 stdlib. ADR0145 Measurement and D-063.
No process is killed/reprioritized; no settings, credentials or noComms files read.
The observer command supplies bounded sanitized engine/receiver facts, NOT a verdict.
Missing/failed observations fail closed. Studio/dry runs never certify the M2.
"""
import argparse
import datetime
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time

CITATION='ADR0145 Measurement and acceptance, fail paragraph; D-021; D-063'

def command(args):
    result=subprocess.run(args,capture_output=True,text=True,timeout=10,check=True)
    if len(result.stdout)>4*1024*1024:raise ValueError('measurement response too large')
    return result.stdout

def parse_ps(text):
    processes={}
    for line in text.splitlines():
        fields=line.split(None,4)
        if len(fields)!=5:raise ValueError('incomplete process observation')
        pid,ppid,rss,nice=map(int,fields[:4])
        processes[pid]=dict(ppid=ppid,rss=rss,nice=nice,birth=fields[4])
    return processes

class Tree:
    def __init__(self,pid,processes):
        if pid not in processes:raise ValueError('process root missing')
        self.pid,self.birth=pid,processes[pid]['birth'];self.members={pid:self.birth}
    def update(self,processes):
        if self.pid not in processes or processes[self.pid]['birth']!=self.birth:
            raise ValueError('process root exited or PID reused')
        live={p:b for p,b in self.members.items() if p in processes and processes[p]['birth']==b}
        while True:
            new={p:v['birth'] for p,v in processes.items() if v['ppid'] in live and p not in live}
            if not new:break
            live.update(new)
        self.members=live
        return live
    def rss(self,processes):
        return sum(processes[p]['rss'] for p in self.update(processes))

def swap_bytes(text):
    match=re.search(r'used\s*=\s*([0-9.]+)([MG])',text)
    if not match:raise ValueError('unreadable swap usage')
    # sysctl prints decimal MiB/GiB; use decimal arithmetic, not a guessed zero.
    from decimal import Decimal
    return int(Decimal(match[1])*(1024**(2 if match[2]=='M' else 3)))

def compressed_bytes(text):
    page=re.search(r'page size of (\d+) bytes',text)
    used=re.search(r'Pages occupied by compressor:\s*(\d+)',text)
    if not page or not used:raise ValueError('unreadable compressed memory')
    return int(page[1])*int(used[1])

def statistics(samples):
    return dict(sampledPeakRSSMiB=max((s.get('combinedMiB',0) for s in samples),default=None),
                sampledPeakEditorRSSMiB=max((s.get('editorMiB',0) for s in samples),default=None),
                secondsOverCombinedRSSLimit=sum(s.get('combinedMiB',0)>6144 for s in samples))

def summary_line(result):
    return 'Sampled peak RSS: '+str(result.get('sampledPeakRSSMiB'))+' MiB; total seconds over 6144 MiB: '+str(result.get('secondsOverCombinedRSSLimit'))

def judge(samples):
    reasons=[]
    def fail(reason):
        if reason not in reasons:reasons.append(reason)
    if not samples:return dict(verdict='FAIL',reasons=['No measurements.'],citation=CITATION,**statistics(samples))
    if {s.get('phase') for s in samples}!={'baseline','edit','after'}:fail('Missing required phase.')
    first=samples[0];editor_over=combined_over=0
    previous={key:first.get(key) for key in ('k2','recoveries','childRestarts')}
    for s in samples:
        required=dict(channels=2,width=1920,height=1080,rateNum=60000,rateDen=1001,
                      previews=False,programRenderers=4,nocomms=True,oraclePassed=True,priorityPassed=True)
        if any(s.get(k)!=v for k,v in required.items()):fail('Missing or wrong playout/noComms/oracle/priority evidence.')
        if s.get('identity')!=first.get('identity') or not s.get('identity'):fail('Build identity changed or absent.')
        if s.get('pressure')!=1:fail('Memory pressure warning or unavailable pressure measurement.')
        if s.get('swapBytes',-1)>first.get('swapBytes',-1):fail('Swap grew (zero allowance).')
        if s.get('swapBytes',-1)<0:fail('Swap measurement missing.')
        for key in previous:
            value=s.get(key)
            if not isinstance(value,int) or value!=previous[key]:fail('On-air counter changed or reset: '+key)
            previous[key]=value
        if s.get('editorState') in ('failed','error'):fail('Editor failed or self-stopped.')
        if s.get('phase')=='edit' and s.get('editorState')!='running':fail('Editor not running during Edit workload.')
        if s.get('phase')=='after' and s.get('editorState')!='stopped':fail('Editor tree remained after leaving Edit.')
        editor_over=editor_over+1 if s.get('editorMiB',-1)>768 else 0
        combined_over=combined_over+1 if s.get('combinedMiB',-1)>6144 else 0
        if editor_over>=2:fail('Editor tree exceeded 768 MiB on two consecutive samples.')
        # D5: ten consecutive 1Hz samples. Short excursions remain in peak/seconds totals.
        if combined_over>=10:fail('Combined RSS exceeded 6144 MiB on ten consecutive 1 Hz samples.')
        if s.get('editorMiB',-1)<0 or s.get('combinedMiB',-1)<0:fail('RSS measurement missing.')
    return dict(verdict='FAIL' if reasons else 'PASS',reasons=reasons,citation=CITATION,**statistics(samples),
                disposition='Edit not allowed on an on-air machine' if reasons else 'Measured gates passed; M2 identity/duration still required')

OBSERVER={'identity','channels','width','height','rateNum','rateDen','previews',
          'programRenderers','editorState','k2','recoveries','childRestarts',
          'oraclePassed','playoutPids','editorPid'}

def observe(argv):
    text=command(argv)
    if len(text)>8192:raise ValueError('observer response exceeds bound')
    result=json.loads(text)
    if set(result)!=OBSERVER:raise ValueError('observer keys differ from the M5 adapter contract')
    if not re.fullmatch('[0-9a-f]{40}',result['identity']):raise ValueError('invalid build identity')
    for key in ('channels','width','height','rateNum','rateDen','programRenderers','k2','recoveries','childRestarts'):
        if type(result[key]) is not int or result[key]<0:raise ValueError('invalid numeric observation')
    if type(result['previews']) is not bool or type(result['oraclePassed']) is not bool:raise ValueError('invalid boolean observation')
    if result['editorState'] not in ('running','stopped','starting','failed','error'):raise ValueError('invalid editor state')
    if not result['playoutPids'] or any(type(p) is not int or p<=0 for p in result['playoutPids']):raise ValueError('invalid process roots')
    if result['editorPid'] is not None and (type(result['editorPid']) is not int or result['editorPid']<=0):raise ValueError('invalid editor root')
    return result

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output',type=Path,required=True)
    parser.add_argument('--nocomms-pid',type=int)
    parser.add_argument('--phase-seconds',type=int,default=600)
    parser.add_argument('--dry-run',action='store_true')
    parser.add_argument('--observer',nargs='+')
    args=parser.parse_args()
    result: dict = {}
    args.output.mkdir(parents=True,exist_ok=False)
    if sys.platform!='darwin':raise ValueError('macOS measurement required')
    if args.dry_run:
        # Actual host memory plumbing only, not synthesized app/NDI/noComms data.
        result=dict(verdict='NOT_YET_EXERCISED',evidence='development-memory-plumbing-only',
                    swapBytes=swap_bytes(command(['sysctl','-n','vm.swapusage'])),
                    compressedBytes=compressed_bytes(command(['vm_stat'])),
                    pressure=int(command(['sysctl','-n','kern.memorystatus_vm_pressure_level'])),citation=CITATION)
        (args.output/'result.json').write_text(json.dumps(result,indent=2)+'\n')
        print('NOT_YET_EXERCISED: development memory plumbing collected; no co-load verdict')
        print('Sampled peak RSS: not measured; total seconds over 6144 MiB: not measured')
        return 0
    if not args.observer or not args.nocomms_pid or args.phase_seconds<600:raise ValueError('observer, noComms root and 600 seconds per phase required')
    if Path(command(['ps','-p',str(args.nocomms_pid),'-o','comm=']).strip()).name!='nocommsd':raise ValueError('noComms root does not identify nocommsd')
    samples=[];trees={};fixed_roots=None
    with (args.output/'samples.jsonl').open('x') as log:
        try:
            for phase in ('baseline','edit','after'):
                if phase!='baseline':
                    input('Start the compiled Edit workload.' if phase=='edit' else 'Leave Edit, then press Enter.')
                start=time.monotonic();deadline=start
                while time.monotonic()-start<=args.phase_seconds:
                    facts=observe(args.observer)
                    processes=parse_ps(command(['ps','-axo','pid=,ppid=,rss=,ni=,lstart=']))
                    roots=tuple(sorted(set(facts.pop('playoutPids'))|{args.nocomms_pid}))
                    if fixed_roots is None:fixed_roots=roots
                    if roots!=fixed_roots:raise ValueError('playout/noComms root changed')
                    editor=facts.pop('editorPid');all_pids=set();editor_pids=set()
                    for pid in roots+((editor,) if editor else ()):
                        if pid not in trees:trees[pid]=Tree(pid,processes)
                        members=trees[pid].update(processes);all_pids.update(members)
                        if pid==editor:editor_pids.update(members)
                    sample=dict(facts,phase=phase,elapsedSeconds=time.monotonic()-start,
                        sampledUtc=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                        editorMiB=sum(processes[p]['rss'] for p in editor_pids)/1024,
                        combinedMiB=sum(processes[p]['rss'] for p in all_pids)/1024,
                        nocomms=args.nocomms_pid in processes,
                        priorityPassed=all(processes[p]['nice']>=10 for p in editor_pids),
                        processMetrics=[dict(pid=p,**processes[p]) for p in sorted(all_pids)],
                        swapBytes=swap_bytes(command(['sysctl','-n','vm.swapusage'])),
                        compressedBytes=compressed_bytes(command(['vm_stat'])),
                        pressure=int(command(['sysctl','-n','kern.memorystatus_vm_pressure_level'])))
                    samples.append(sample);log.write(json.dumps(sample)+'\n');log.flush()
                    deadline+=1;time.sleep(max(0,deadline-time.monotonic()))
            result=judge(samples)
        except (ValueError,subprocess.SubprocessError,OSError,EOFError) as error:
            result=dict(verdict='FAIL',reasons=[str(error)],citation=CITATION,
                        disposition='Edit not allowed on an on-air machine')
    result.update(statistics(samples))
    result['evidence']='measured-host-only; M2 hardware identity must be reviewed'
    (args.output/'result.json').write_text(json.dumps(result,indent=2)+'\n')
    print(result['verdict']+' — '+result.get('disposition',''))
    print(summary_line(result))
    return 0 if result['verdict']=='PASS' else 1

if __name__=='__main__':
    try:sys.exit(main())
    except (ValueError,OSError,subprocess.SubprocessError) as error:
        print('FAIL: '+str(error),file=sys.stderr);sys.exit(1)

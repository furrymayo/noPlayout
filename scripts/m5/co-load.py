#!/usr/bin/env python3
"""M5 co-load evidence, Python3.9 stdlib. ADR0145 Measurement and D-063.
Observed apps/noComms are never killed/reprioritized; only the owned observer is cleaned up.
No settings, credentials or noComms files are read by this measurement driver.
The observer command supplies bounded sanitized engine/receiver facts, NOT a verdict.
Missing/failed observations fail closed. Studio/dry runs never certify the M2.
"""
import argparse
import datetime
import json
import os
from pathlib import Path
import re
import selectors
import signal
import subprocess
import sys
import threading
import time
from observer import StepLog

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
        if s.get('childRestarts')!=0:fail('Observed role replacement during the co-load window.')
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
    return validate_observation(command(argv))

def validate_observation(text):
    if len(text)>8192:raise ValueError('observer response exceeds bound')
    result=json.loads(text)
    if not isinstance(result,dict) or set(result)!=OBSERVER:raise ValueError('observer keys differ from the M5 adapter contract')
    if not isinstance(result['identity'],str) or not re.fullmatch('[0-9a-f]{40}',result['identity']):raise ValueError('invalid build identity')
    for key in ('channels','width','height','rateNum','rateDen','programRenderers','k2','recoveries','childRestarts'):
        if type(result[key]) is not int or result[key]<0:raise ValueError('invalid numeric observation')
    if type(result['previews']) is not bool or type(result['oraclePassed']) is not bool:raise ValueError('invalid boolean observation')
    if result['editorState'] not in ('running','stopped','starting','failed','error'):raise ValueError('invalid editor state')
    if not isinstance(result['playoutPids'],list) or not result['playoutPids'] or any(type(p) is not int or p<=0 for p in result['playoutPids']):raise ValueError('invalid process roots')
    if result['editorPid'] is not None and (type(result['editorPid']) is not int or result['editorPid']<=0):raise ValueError('invalid editor root')
    return result

class ObserverStream:
    """One owned child per window; no per-invocation counter reset."""
    def __init__(self,argv,output):
        self.error_path=output/'observer-errors.log'
        self.errors=self.error_path.open('xb')
        try:self.child=subprocess.Popen(argv,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=self.errors,start_new_session=True)
        except BaseException:self.errors.close();raise
        assert self.child.stdin is not None and self.child.stdout is not None
        self.stdin=self.child.stdin;self.stdout=self.child.stdout
        self.buffer=b'';self.selector=selectors.DefaultSelector()
        self.selector.register(self.stdout,selectors.EVENT_READ)
        if '--producer-ready' in argv:
            try:
                # Startup is BEFORE phase timing or the first 2.5 s sample budget.
                # This does not turn readiness into an observation/oracle verdict.
                deadline=time.monotonic()+2100
                while b'\n' not in self.buffer:
                    remaining=deadline-time.monotonic()
                    if remaining<=0 or not self.selector.select(remaining):raise ValueError('receiver startup timeout')
                    data=os.read(self.stdout.fileno(),1025)
                    if not data:raise ValueError('receiver failed before measured samples')
                    self.buffer+=data
                    if len(self.buffer)>1024:raise ValueError('invalid receiver startup response')
                line,self.buffer=self.buffer.split(b'\n',1)
                if line!=b'M5_RECEIVER_READY' or self.buffer:raise ValueError('receiver startup response mismatch')
            except BaseException:self.close();raise
    def sample(self,phase,step=None):
        request=dict(phase=phase)
        if step is not None:request['step']=step
        try:self.stdin.write((json.dumps(request)+'\n').encode());self.stdin.flush()
        except (OSError,ValueError):raise ValueError('observer stream failed before sample') from None
        deadline=time.monotonic()+2.5
        while b'\n' not in self.buffer:
            remaining=deadline-time.monotonic()
            if remaining<=0 or not self.selector.select(remaining):raise ValueError('observer sample timeout/stale')
            data=os.read(self.stdout.fileno(),8193)
            if not data:
                self.errors.flush()
                # Forward only this fixed reason code, never arbitrary child stderr.
                with self.error_path.open('rb') as errors:reason=errors.read(4096)
                if b'observer: editor-teardown-incomplete' in reason:raise ValueError('editor-teardown-incomplete')
                raise ValueError('observer failed/closed; retained sanitized observer-errors.log')
            self.buffer+=data
            if len(self.buffer)>8192:raise ValueError('oversized observer stream response')
        line,self.buffer=self.buffer.split(b'\n',1)
        return validate_observation(line.decode('utf8'))
    def close(self):
        self.selector.close()
        forced=False
        try:
            self.stdin.close();self.child.wait(timeout=2)
        except (OSError,subprocess.TimeoutExpired):
            try:os.killpg(self.child.pid,signal.SIGTERM)
            except ProcessLookupError:pass
            try:self.child.wait(timeout=2)
            except subprocess.TimeoutExpired:
                try:os.killpg(self.child.pid,signal.SIGKILL)
                except ProcessLookupError:pass
                self.child.wait()
        finally:
            self.stdout.close();self.errors.close()
            # The observer may have exited while unwinding its own cleanup. Its
            # newly owned group, including the inherited native child, must not
            # survive. Never signal any discovered/observed app or noComms group.
            try:os.killpg(self.child.pid,signal.SIGKILL)
            except ProcessLookupError:pass
            else:forced=True
        return 1 if forced else self.child.returncode

def phase_steps(seconds,steps,context,prompt=input):
    """Keep sampling through logged entry and the bounded five-second teardown."""
    for phase in ('baseline','edit','after'):
        start=time.monotonic();deadline=start;ack=None;errors=[];leaving=False
        while True:
            if time.monotonic()-start>=seconds:
                if phase=='after':break
                if ack is None:
                    ack=threading.Event()
                    if phase=='baseline':steps.record('enter Edit','start')
                    def ask(event=ack,message=('Enter Edit, then press Enter.' if phase=='baseline' else 'Prepare to leave Edit, then press Enter. Do not leave yet.')):
                        try:prompt(message)
                        except (EOFError,OSError):errors.append('phase confirmation unavailable')
                        finally:event.set()
                    threading.Thread(target=ask,daemon=True).start()
                if ack.is_set():
                    if errors:raise ValueError(errors[0])
                    if phase=='baseline' and context.get('editorPid') is not None:
                        steps.record('enter Edit','end');break
                    if phase=='edit':
                        if not leaving:
                            steps.record('leave Edit','start');leaving=True
                            print('Leave Edit now. The editor tree must stop within five seconds.',flush=True)
                        elif context.get('editorPid') is None and context.get('editorState')=='stopped':
                            steps.record('leave Edit','end');break
            yield phase,start,steps.seq or None
            deadline+=1;time.sleep(max(0,deadline-time.monotonic()))

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output',type=Path,required=True)
    parser.add_argument('--nocomms-pid',type=int)
    parser.add_argument('--phase-seconds',type=int,default=600)
    parser.add_argument('--run-id')
    parser.add_argument('--dry-run',action='store_true')
    parser.add_argument('--observer',nargs=argparse.REMAINDER,help='persistent observer command and arguments; must be last')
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
        if args.observer:
            stream=ObserverStream(args.observer,args.output)
            try:
                result['observerSamples']=[stream.sample('baseline')]
                time.sleep(1)
                result['observerSamples'].append(stream.sample('baseline'))
                result['evidence']='development-memory-and-observer-plumbing-only; not physical acceptance'
            finally:stream.close()
        (args.output/'result.json').write_text(json.dumps(result,indent=2)+'\n')
        print('NOT_YET_EXERCISED: development memory plumbing collected; no co-load verdict')
        print('Sampled peak RSS: not measured; total seconds over 6144 MiB: not measured')
        return 0
    if not args.observer or not args.nocomms_pid or args.phase_seconds<600 or not args.run_id:raise ValueError('observer, run id, noComms root and 600 seconds per phase required')
    if Path(command(['ps','-p',str(args.nocomms_pid),'-o','comm=']).strip()).name!='nocommsd':raise ValueError('noComms root does not identify nocommsd')
    samples=[];trees={};fixed_roots=None;context={}
    steps=StepLog(args.output/'runner-steps.jsonl',args.run_id)
    stream=ObserverStream(args.observer,args.output)
    with (args.output/'samples.jsonl').open('x') as log:
        try:
            for phase,start,step in phase_steps(args.phase_seconds,steps,context):
                facts=stream.sample(phase,step)
                context.update(editorPid=facts['editorPid'],editorState=facts['editorState'])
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
            result=judge(samples)
        except (ValueError,subprocess.SubprocessError,OSError,EOFError) as error:
            result=dict(verdict='FAIL',reasons=[str(error)],citation=CITATION,
                        disposition='Edit not allowed on an on-air machine')
        finally:
            if stream.close()!=0:
                result=dict(verdict='FAIL',reasons=result.get('reasons',[])+['Owned observer/receiver session did not close cleanly.'],citation=CITATION,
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

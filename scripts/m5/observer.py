#!/usr/bin/env python3
"""Bounded M5 co-load observer. Sampled role replacements, not OS lifecycle history.
Only sanitized OBSERVER JSON goes to stdout. Receiver producer remains TODO(M5-K).
"""
import argparse
import ctypes
from email.utils import parsedate_to_datetime
import hashlib
import http.client
import json
import math
import os
from pathlib import Path
import re
import socket
import subprocess
import sys
import threading
import time

MAX_BODY=256*1024
TIMEOUT=.6
MAX_GAP=2.5
PHASES=('baseline','edit','after')

class ObservationError(ValueError):pass

def require(ok,reason):
    if not ok:raise ObservationError(reason)

def field(obj,key):
    require(isinstance(obj,dict) and key in obj,'missing required field: '+key)
    return obj[key]

def integer(value,name,minimum=0):
    require(type(value) is int and value>=minimum,'invalid '+name)
    return value

def pid(value,name):
    return None if value is None else integer(value,name,1)

def pairs(items):
    result={}
    for key,value in items:
        require(key not in result,'unparseable duplicate JSON key')
        result[key]=value
    return result

def decode(data,name):
    try:return json.loads(data,object_pairs_hook=pairs)
    except (UnicodeError,json.JSONDecodeError,RecursionError):raise ObservationError('unparseable '+name) from None

def contained(root,path):
    root=Path(root).resolve();path=Path(path)
    require(path.is_absolute() and root in path.parents,'path outside kit')
    require(not any(p.is_symlink() for p in (path,*path.parents)),'symlink in kit path')
    require(path.resolve()==path,'noncanonical kit path')
    return path

def read_bytes(path,limit,name):
    try:
        require(not path.is_symlink(),'symlink '+name)
        require(path.is_file(),'missing or nonregular '+name)
        with path.open('rb') as stream:data=stream.read(limit+1)
        require(len(data)<=limit,'oversized '+name)
        return data
    except OSError:raise ObservationError('missing or unreadable '+name) from None

def file_hash(path):
    digest=hashlib.sha256()
    try:
        require(path.is_file() and not path.is_symlink(),'identity executable is not regular')
        with path.open('rb') as stream:
            for block in iter(lambda:stream.read(1024*1024),b''):digest.update(block)
    except OSError:raise ObservationError('identity executable unreadable') from None
    return digest.hexdigest()

class ProcessProbe:
    """No command arguments/environments are read, so launch credentials cannot leak."""
    def snapshot(self):
        try:result=subprocess.run(['ps','-axo','pid=,ppid=,lstart=,comm='],capture_output=True,text=True,timeout=TIMEOUT,check=True)
        except subprocess.TimeoutExpired:raise ObservationError('process timeout') from None
        except (OSError,subprocess.SubprocessError):raise ObservationError('process table unavailable') from None
        require(len(result.stdout)<=4*1024*1024,'oversized process table')
        rows={}
        for line in result.stdout.splitlines():
            parts=line.split(None,7)
            require(len(parts)==8,'unparseable process table')
            try:p,parent=int(parts[0]),int(parts[1])
            except ValueError:raise ObservationError('unparseable process PID') from None
            rows[p]=dict(ppid=parent,birth=' '.join(parts[2:7]),exe=parts[7])
        return rows
    def executable(self,process):
        if sys.platform=='darwin':
            lib=ctypes.CDLL('/usr/lib/libproc.dylib');buffer=ctypes.create_string_buffer(4096)
            lib.proc_pidpath.argtypes=[ctypes.c_int,ctypes.c_void_p,ctypes.c_uint32]
            lib.proc_pidpath.restype=ctypes.c_int
            require(lib.proc_pidpath(process,buffer,len(buffer))>0,'identity executable unknown')
            return Path(os.fsdecode(buffer.value))
        if sys.platform.startswith('linux'):
            try:return Path(os.readlink('/proc/'+str(process)+'/exe'))
            except OSError:raise ObservationError('identity executable unknown') from None
        raise ObservationError('identity executable platform unsupported')

def descendants(rows,parent):
    require(parent in rows,'missing process root')
    found={parent}
    while True:
        added={p for p,v in rows.items() if v['ppid'] in found and p not in found}
        if not added:return found-{parent}
        found.update(added)

def holder(profile):
    text=read_bytes(profile/'engine.holder',256,'engine holder').decode('ascii')
    match=re.fullmatch(r'pid ([1-9][0-9]*) port ([1-9][0-9]*)\s*',text)
    if match is None:raise ObservationError('unparseable engine holder')
    process,port=map(int,match.groups());require(port<=65535,'invalid engine port')
    return process,port

def health_read(profile):
    expected,port=holder(profile)
    token=read_bytes(profile/'engine.token',256,'isolated launch token').strip()
    require(bool(token) and all(32<=b<127 for b in token),'invalid isolated launch token')
    connection=http.client.HTTPConnection('127.0.0.1',port,timeout=TIMEOUT)
    expired=threading.Event();timer=None
    try:
        started=time.monotonic()
        connection.connect();wire=connection.sock
        assert wire is not None
        remaining=TIMEOUT-(time.monotonic()-started)
        require(remaining>0,'health timeout')
        def interrupt():
            expired.set()
            try:wire.shutdown(socket.SHUT_RDWR)
            except OSError:pass
        timer=threading.Timer(remaining,interrupt);timer.start()
        connection.request('GET','/api/v1/health',headers={'x-noplayout-token':token.decode('ascii'),'Cache-Control':'no-cache'})
        response=connection.getresponse()
        require(response.status==200,'health status failure')
        date=response.getheader('Date')
        if date is None:raise ObservationError('missing health timestamp')
        try:age=time.time()-parsedate_to_datetime(date).timestamp()
        except (TypeError,ValueError,OverflowError):raise ObservationError('unparseable health timestamp') from None
        require(-1<=age<=MAX_GAP,'stale health timestamp')
        size=response.getheader('Content-Length')
        if size is not None:
            require(size.isdigit(),'unparseable health length');require(int(size)<=MAX_BODY,'oversized health body')
        data=response.read(MAX_BODY+1);require(not expired.is_set(),'health timeout');require(len(data)<=MAX_BODY,'oversized health body')
        return decode(data,'health'),expected
    except (socket.timeout,TimeoutError):raise ObservationError('health timeout') from None
    except (OSError,http.client.HTTPException):
        raise ObservationError('health timeout' if expired.is_set() else 'health read failed') from None
    finally:
        if timer is not None:timer.cancel();timer.join()
        connection.close()

class StepLog:
    """Runner-owned, flushed before a step ID can authorize any observation."""
    def __init__(self,path,run_id,clock=time.monotonic):
        self.path=path;self.run_id=run_id;self.clock=clock;self.seq=0
        with path.open('x'):pass
    def record(self,kind,event):
        self.seq+=1
        row=dict(format='m5-coload-step/1',runId=self.run_id,seq=self.seq,kind=kind,event=event,startedMono=self.clock())
        with self.path.open('a') as stream:stream.write(json.dumps(row)+'\n');stream.flush()
        return self.seq

class EditorLifecycle:
    def __init__(self,path,run_id,clock):
        self.path=path;self.run_id=run_id;self.clock=clock;self.seq=0
        self.active=None;self.leave=None;self.previous=None;self.starts=0;self.teardowns=0
    def step(self,seq):
        if seq is None:
            require(self.seq==0,'missing runner step sequence')
            return
        integer(seq,'step sequence',1)
        rows=[decode(line,'runner step') for line in read_bytes(self.path,65536,'runner step log').splitlines()]
        require(bool(rows) and field(rows[-1],'seq')==seq and seq>=self.seq,'stale or missing runner step')
        for index,row in enumerate(rows,1):
            require(field(row,'format')=='m5-coload-step/1' and field(row,'runId')==self.run_id,'runner step run mismatch')
            require(field(row,'seq')==index,'runner step sequence mismatch')
            if index<=self.seq:continue
            kind=field(row,'kind');event=field(row,'event');stamp=field(row,'startedMono')
            require(kind in ('enter Edit','leave Edit') and event in ('start','end'),'invalid runner step')
            require(type(stamp) in (int,float) and math.isfinite(stamp) and 0<=stamp<=self.clock(),'invalid runner step timestamp')
            if event=='start':
                if kind=='leave Edit':
                    require(self.leave is None or self.leave['complete'],'editor-teardown-incomplete')
                    self.leave=dict(start=stamp,complete=False)
                self.active=dict(kind=kind,start=stamp)
            else:
                require(self.active is not None and self.active['kind']==kind,'runner step end mismatch')
                self.active=None
            self.seq=index
    def observe(self,process,state,tree_present,step=None):
        self.step(step);now=self.clock();changed=False
        if self.previous is not None:
            old_pid,old_state=self.previous
            if process!=old_pid:
                if old_pid is None and process is not None:
                    if self.active is not None and self.active['kind']=='enter Edit':self.starts+=1
                    else:changed=True
                elif process is None:
                    normal=self.active is not None and self.active['kind']=='leave Edit' and self.leave is not None and now-self.leave['start']<=5 and state in ('idle','stopped') and not tree_present
                    if normal and self.leave is not None:self.teardowns+=1;self.leave['complete']=True
                    else:changed=True
                else:changed=True
            if state=='failed' and old_state!='failed':changed=True
        # Reaching explicit inactive/no-tree inside the window also completes a
        # leave step if it began with an already-inactive editor; no fake teardown.
        if self.leave is not None and not self.leave['complete']:
            if now-self.leave['start']<=5 and process is None and state in ('idle','stopped') and not tree_present:self.leave['complete']=True
            require(self.leave['complete'] or now-self.leave['start']<5,'editor-teardown-incomplete')
        self.previous=(process,state)
        return changed

class Sampler:
    def __init__(self,kit,profile,output,run_id,probe=None,clock=time.monotonic,step_log=None):
        self.kit=Path(kit).resolve();self.profile=contained(self.kit,profile);self.output=contained(self.kit,output)
        require(self.kit/'work/profiles' in self.profile.parents,'profile outside isolated kit profiles')
        require(self.kit/'results' in self.output.parents,'output outside kit results')
        require(re.fullmatch(r'[A-Za-z0-9_-]{1,96}',run_id) is not None,'invalid run id')
        self.run_id=run_id;self.probe=probe if probe is not None else ProcessProbe();self.clock=clock
        self.previous=None;self.last=None;self.count=0;self.helpers={};self.failed=False
        self.lifecycle=EditorLifecycle(contained(self.kit,step_log) if step_log is not None else self.output/'runner-steps.jsonl',run_id,clock)
        self.diagnostics=self.output/'helper-churn.jsonl'
        try:
            with self.diagnostics.open('x'):pass
        except OSError:raise ObservationError('diagnostics destination must be new') from None
    def identity(self,process):
        head=read_bytes(self.kit/'VERSION',128,'kit VERSION').decode('ascii').strip()
        require(re.fullmatch('[0-9a-f]{40}',head) is not None,'invalid identity VERSION')
        executable=self.probe.executable(process)
        try:executable=contained(self.kit,executable)
        except ObservationError:raise ObservationError('identity executable outside kit') from None
        require(executable==self.kit/'bin/noplayout-engine','identity engine executable mismatch')
        inventory=decode(read_bytes(self.kit/'inventory.json',16*1024*1024,'inventory'),'inventory')
        require(isinstance(inventory,dict) and 'bin/noplayout-engine' in inventory,'missing identity inventory hash')
        require(file_hash(executable)==inventory['bin/noplayout-engine'],'identity executable hash mismatch')
        return head
    def receiver(self,phase,source_names,rate):
        path=contained(self.kit,self.output/'receiver'/(phase+'.json'))
        doc=decode(read_bytes(path,MAX_BODY,'receiver report'),'receiver report')
        require(field(doc,'runId')==self.run_id,'receiver run mismatch')
        require(field(doc,'phase')==phase,'receiver phase mismatch')
        stamp=integer(field(doc,'writtenUnixMs'),'receiver timestamp')
        require(-1000<=time.time()*1000-stamp<=MAX_GAP*1000,'stale receiver timestamp')
        sources=field(doc,'sources');require(isinstance(sources,list) and bool(sources),'missing receiver sources')
        names=[];passed=True
        for row in sources:
            name=field(row,'source');require(isinstance(name,str),'invalid receiver source');names.append(name)
            require((field(row,'rateNum'),field(row,'rateDen'))==rate,'receiver rate mismatch')
            verdict=field(field(row,'report'),'pass');require(type(verdict) is bool,'missing receiver pass')
            passed=passed and verdict
        require(len(names)==len(set(names)) and set(names)==source_names,'receiver source mismatch')
        return passed
    def sample(self,phase,step=None):
        require(not self.failed,'previous observer sample failed')
        self.failed=True
        require(phase in PHASES,'invalid phase')
        if self.last is not None:require(self.clock()-self.last<=MAX_GAP,'stale observer sample gap')
        try:result=self._sample(phase,step)
        except (KeyError,TypeError,UnicodeError,AttributeError,RecursionError):raise ObservationError('unparseable required health/process fact') from None
        except OSError:raise ObservationError('observer file/process fact unavailable') from None
        self.failed=False
        return result
    def _sample(self,phase,step):
        health,expected=health_read(self.profile);rows=self.probe.snapshot()
        engine=field(health,'engine');engine_pid=integer(field(engine,'pid'),'engine pid',1)
        require(engine_pid==expected and engine_pid in rows,'missing or stale engine process')
        identity=self.identity(engine_pid);epoch=field(health,'epoch')
        # Include this kit's Tauri parent when present; measuring only its engine
        # would omit the app/UI descendant tree from combined RSS.
        playout_root=engine_pid;parent=rows[engine_pid]['ppid']
        if parent in rows and Path(rows[parent]['exe']).name=='noplayout-app':
            executable=contained(self.kit,self.probe.executable(parent))
            require(executable==self.kit/'bin/noplayout-app','identity app parent outside kit')
            playout_root=parent
        require(isinstance(epoch,str) and bool(epoch) and len(epoch)<=128,'invalid engine epoch')
        uptime=integer(field(engine,'uptime_ms'),'engine uptime')
        previews=field(engine,'previewMonitorsEffective');require(type(previews) is bool,'invalid previews')
        channels=field(health,'channels');require(isinstance(channels,list) and bool(channels),'missing channels')
        signatures={};parents=set();formats=set();sources=set();k2=recoveries=0
        for channel in channels:
            id=field(channel,'id');require(isinstance(id,str) and bool(id) and id not in signatures,'invalid channel identity')
            fmt=field(channel,'format')
            formats.add(tuple(integer(field(fmt,k),'channel format',1) for k in ('width','height','rate_num','rate_den')))
            supervisor=field(channel,'supervisor')
            active_pid=pid(field(field(channel,'renderer'),'pid'),'renderer pid')
            standby_pid=pid(field(supervisor,'standbyPid'),'standby pid')
            require(active_pid==pid(field(supervisor,'activePid'),'active pid'),'inconsistent renderer pid')
            # ChannelHealth.standby is serde-omitted only when no standby exists;
            # supervisor.standbyPid explicitly confirms None in that case.
            if 'standby' not in channel:require(standby_pid is None,'missing standby health')
            else:require(pid(field(channel['standby'],'pid'),'standby pid')==standby_pid,'inconsistent standby pid')
            for process in (active_pid,standby_pid):
                if process is not None:
                    require(process in rows and rows[process]['ppid']==engine_pid,'missing renderer process')
                    require(Path(rows[process]['exe']).name=='noplayout-renderer','renderer executable inconsistent')
                    require(process not in parents,'duplicate renderer process');parents.add(process)
            active_inc=pid(field(supervisor,'activeInc'),'renderer incarnation');standby_inc=pid(field(supervisor,'standbyInc'),'standby incarnation')
            generation=integer(field(supervisor,'outputGeneration'),'output generation')
            promotions=integer(field(supervisor,'promotions'),'promotions');cold=integer(field(supervisor,'coldRestores'),'cold restores')
            failures=integer(field(field(field(channel,'recovery'),'standby'),'launchFailures'),'standby launch failures')
            records=field(supervisor,'records');require(isinstance(records,list),'invalid supervisor records')
            record_ids=set()
            for record in records:
                kind=field(record,'kind');require(kind in ('K1','K2','K2g','K3a','K3b','K4','K5','K6'),'invalid record kind')
                key=(kind,integer(field(record,'detectedNs'),'record time'),integer(field(record,'failedInc'),'record incarnation'))
                require(key not in record_ids,'duplicate supervisor record');record_ids.add(key)
                k2+=kind=='K2'
            recoveries+=promotions+cold
            signatures[id]=dict(renderer=(active_pid,active_inc),standby=(standby_pid,standby_inc),generation=generation,
                                recoveries=promotions+cold,records=record_ids,failures=failures)
            senders=field(field(channel,'ndi'),'senders');require(isinstance(senders,list) and bool(senders),'missing oracle source names')
            for sender in senders:
                name=field(sender,'name');require(isinstance(name,str) and bool(name) and name not in sources,'invalid oracle source name');sources.add(name)
        require(len(formats)==1,'inconsistent channel format');width,height,num,den=next(iter(formats))
        editor=field(health,'editor');state=field(editor,'state');require(state in ('idle','stopped','starting','running','failed'),'invalid editor state')
        editor_pid=pid(editor.get('pid'),'editor pid')
        # EditorPreviewHealth deliberately serde-omits a None pid. No other missing
        # required fact defaults, and None must be corroborated by the process table.
        extra={p for p,v in rows.items() if v['ppid']==engine_pid and Path(v['exe']).name=='noplayout-renderer' and p not in parents}
        if state in ('idle','stopped'):
            require(editor_pid is None and not extra,'editor state inconsistent with live tree');state='stopped'
        elif state=='running':require(editor_pid is not None,'missing running editor pid')
        if editor_pid is not None:
            require(editor_pid in rows and rows[editor_pid]['ppid']==engine_pid,'missing editor process')
            require(Path(rows[editor_pid]['exe']).name=='noplayout-renderer','editor executable inconsistent')
        require(extra<=({editor_pid} if editor_pid else set()),'editor tree inconsistent')
        current=dict(engine=(engine_pid,epoch),uptime=uptime,channels=signatures,editor=(editor_pid,state))
        changed=False
        if self.previous is not None:
            old=self.previous
            require(set(old['channels'])==set(signatures),'missing or changed channel set')
            changed=current['engine']!=old['engine']
            if not changed:require(uptime>old['uptime'],'stale health uptime')
            for id,new in signatures.items():
                before=old['channels'][id]
                require(new['recoveries']>=before['recoveries'] and new['records']>=before['records'],'stale/reset recovery records')
                changed=changed or any(new[k]!=before[k] for k in ('renderer','standby','generation')) or new['recoveries']>before['recoveries'] or bool(new['records']-before['records']) or (before['failures']==0 and new['failures']>0)
        editor_changed=self.lifecycle.observe(editor_pid,state,bool(extra),step)
        changed=changed or editor_changed
        oracle=self.receiver(phase,sources,(num,den))
        now=self.clock()
        if self.last is not None:require(now-self.last<=MAX_GAP,'stale observer sample gap')
        # One interval, one count, irrespective of how many signals changed.
        self.count+=bool(changed)
        helper_sets={p:{(q,rows[q]['birth']) for q in descendants(rows,p)} for p in parents|({editor_pid} if editor_pid else set())}
        churn=[]
        for parent in set(helper_sets)|set(self.helpers):
            before=self.helpers.get(parent,set());after=helper_sets.get(parent,set())
            if self.previous is not None and before!=after:
                churn.append(dict(parentPid=parent,added=[dict(pid=p,birth=b) for p,b in sorted(after-before)],removed=[dict(pid=p,birth=b) for p,b in sorted(before-after)]))
        line=json.dumps(dict(sampledMonoNs=int(now*1e9),phase=phase,helperChurn=churn,
                             editorStarts=self.lifecycle.starts,editorTeardowns=self.lifecycle.teardowns,stepSequence=self.lifecycle.seq))+'\n'
        require(len(line)<=64*1024,'oversized helper diagnostics')
        require(not self.diagnostics.is_symlink() and self.diagnostics.is_file(),'invalid helper diagnostics')
        with self.diagnostics.open('a') as log:log.write(line)
        self.helpers=helper_sets;self.previous=current;self.last=now
        return dict(identity=identity,channels=len(channels),width=width,height=height,rateNum=num,rateDen=den,previews=previews,
                    programRenderers=len(parents),editorState=state,k2=k2,recoveries=recoveries,childRestarts=self.count,
                    oraclePassed=oracle,playoutPids=[playout_root],editorPid=editor_pid)

def main():
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--config',type=Path,required=True);parser.add_argument('--stream',action='store_true');parser.add_argument('--producer-ready',action='store_true')
    args=parser.parse_args()
    config=decode(read_bytes(args.config,8192,'observer config'),'observer config')
    sampler=Sampler(config['kit'],config['profile'],config['output'],config['runId'],step_log=config.get('stepLog'))
    require(args.stream,'observer requires persistent stream mode')
    producer=None
    try:
        if config.get('receiverProducer') is True:
            from coload_receiver import Producer
            producer=Producer(sampler)
        if args.producer_ready:
            require(producer is not None,'receiver producer required before readiness')
            print('M5_RECEIVER_READY',flush=True)
        for line in sys.stdin:
            require(len(line)<=256,'oversized observer request')
            request=decode(line,'observer request');require(isinstance(request,dict) and set(request) in ({'phase'},{'phase','step'}),'invalid observer request')
            if producer is not None:producer.snapshot(request['phase'],step=request.get('step'))
            print(json.dumps(sampler.sample(request['phase'],step=request.get('step'))),flush=True)
        return 0
    finally:
        if producer is not None:producer.close()

if __name__=='__main__':
    import signal
    def interrupted(*_):raise ObservationError('observer stopped; closing owned receiver')
    signal.signal(signal.SIGTERM,interrupted)
    signal.signal(signal.SIGINT,interrupted)
    try:sys.exit(main())
    except ObservationError as error:print('observer: '+str(error),file=sys.stderr);sys.exit(1)
    except (OSError,ValueError,KeyError,TypeError,UnicodeError):
        print('observer: invalid or unavailable configuration/fact',file=sys.stderr);sys.exit(1)

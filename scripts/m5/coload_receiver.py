"""Persistent acceptance-only receiver lifecycle. No observed process is modified."""
import json,os,subprocess,time
from pathlib import Path
from capture_storage import atomic_json
from observer import (MAX_BODY,MAX_GAP,PHASES,ObservationError,contained,decode,field,file_hash,
                      health_read,integer,read_bytes,require)


def sources(health):
    groups=[];names=set();channels=field(health,'channels')
    require(isinstance(channels,list) and len(channels)==2,'receiver requires two configured channels')
    for channel in channels:
        fmt=field(channel,'format')
        require(tuple(field(fmt,k) for k in ('width','height','rate_num','rate_den'))==(1920,1080,60000,1001),'receiver channel format mismatch')
        ndi=field(channel,'ndi');require(field(ndi,'enabled') is True,'receiver NDI not enabled')
        layout=field(ndi,'layout');fill=field(ndi,'fill_type')
        require(layout in ('fill_key','fill_alpha') and fill in ('shaped','unshaped'),'receiver missing configured layout/fill type')
        senders=field(ndi,'senders');require(isinstance(senders,list),'receiver sender array required')
        kinds={}
        for row in senders:
            name=field(row,'name');kind=field(row,'kind')
            require(isinstance(name,str) and name.startswith('NOPLAYOUT M5 ') and len(name)<=256 and not any(ord(c)<32 for c in name),'receiver refuses unowned source before receiving')
            require(name not in names and kind not in kinds,'receiver duplicate source or plane');names.add(name);kinds[kind]=name
        if layout=='fill_key':
            require(set(kinds)=={'fill','key'} and kinds['fill'].endswith(' FILL') and kinds['key']==kinds['fill'][:-5]+' KEY','receiver exact configured FILL/KEY names differ')
            base=kinds['fill'][:-5];ordered=[kinds['fill'],kinds['key']]
        else:
            require(set(kinds)=={'fill_alpha'},'receiver missing configured FillAlpha source')
            base=kinds['fill_alpha'];ordered=[base]
        groups.append(dict(name=base,sources=ordered,layout=layout.replace('_','-'),fill=fill))
    return groups


def validate_envelope(value,run_id,phase,names):
    require(field(value,'runId')==run_id and field(value,'phase')==phase,'receiver run/phase mismatch')
    stamp=integer(field(value,'writtenUnixMs'),'receiver actual frame watermark')
    require(-1000<=time.time()*1000-stamp<=MAX_GAP*1000,'receiver stale frame watermark')
    rows=field(value,'sources');require(isinstance(rows,list) and bool(rows),'receiver missing sources')
    actual=[]
    for row in rows:
        actual.append(field(row,'source'))
        require((field(row,'rateNum'),field(row,'rateDen'))==(60000,1001),'receiver rate mismatch')
        report=field(row,'report');require(field(report,'pass') is True,'receiver original oracle refused')
        require(integer(field(report,'frames'),'receiver judged frames',1)>=600,'receiver empty/incomplete report')
        require(isinstance(field(report,'receiver'),dict) and field(report,'failures')==[],'receiver incomplete original report')
    require(len(actual)==len(set(actual)) and set(actual)==names,'receiver source mismatch')
    return value


class Producer:
    """ONE child/session; any failure latches and can never create a new baseline."""
    def __init__(self,sampler):
        self.sampler=sampler;self.child=None;self.log=None;self.seq=0;self.failed=False;self.phase='baseline'
        root=sampler.kit;out=sampler.output
        health,process=health_read(sampler.profile)
        sampler.identity(process) # Existing exact executable/inventory ownership rule.
        groups=sources(health);self.names={n for g in groups for n in g['sources']}
        executable=contained(root,root/'bin/tests/m5_coload_transport')
        inventory=decode(read_bytes(root/'inventory.json',16*1024*1024,'inventory'),'inventory')
        require(file_hash(executable)==inventory.get('bin/tests/m5_coload_transport'),'receiver executable hash mismatch')
        self.directory=contained(root,out/'receiver/session');self.directory.mkdir(exist_ok=False)
        self.request=self.directory/'request.json';self.stop=self.directory/'stop';self.result=self.directory/'snapshot.json'
        atomic_json(self.directory/'plan.json',dict(runId=sampler.run_id,out=str(self.directory),groups=groups))
        atomic_json(self.request,dict(seq=0,phase='baseline'))
        env={k:v for k,v in os.environ.items() if not k.startswith('NOPLAYOUT_')}
        env['NOPLAYOUT_M5_COLOAD_PLAN']=str(self.directory/'plan.json')
        self.log=(self.directory/'transport.log').open('xb')
        try:
            self.child=subprocess.Popen([str(executable),'m5_coload_transport_entry','--exact','--ignored','--nocapture'],env=env,stdout=self.log,stderr=subprocess.STDOUT)
            # The native helper enforces the ORIGINAL per-plane 60 s lead-in
            # and 10 s frame watchdog while collecting the original 120+600
            # frames. Startup is outside measured samples but inside the existing
            # runner's 2100 s lifetime cap; it never shortens/extends oracle rules.
            deadline=time.monotonic()+2100
            while not (self.directory/'ready.json').is_file():
                self.alive()
                if time.monotonic()>=deadline:raise ObservationError('receiver runner lifetime cap exceeded before readiness')
                time.sleep(.05)
            require(decode(read_bytes(self.directory/'ready.json',1024,'receiver readiness'),'receiver readiness').get('status')=='PASS','receiver readiness refused')
        except BaseException:self.failed=True;self.close();raise
    def alive(self):
        require(not self.failed and self.child is not None and self.child.poll() is None,'receiver persistent session failed; no restart')
    def snapshot(self,phase,step=None):
        try:
            self.alive();require(phase in PHASES,'receiver invalid phase')
            # Corroborate the same sequenced runner log before changing phases.
            self.sampler.lifecycle.step(step)
            self.seq+=1;atomic_json(self.request,dict(seq=self.seq,phase=phase))
            deadline=time.monotonic()+1.5
            while True:
                self.alive()
                if self.result.is_file():
                    value=decode(read_bytes(self.result,MAX_BODY,'receiver snapshot'),'receiver snapshot')
                    if value.get('requestSeq')==self.seq:break
                if time.monotonic()>=deadline:raise ObservationError('receiver snapshot timeout')
                time.sleep(.005)
            validate_envelope(value,self.sampler.run_id,phase,self.names)
            self.phase=phase
            atomic_json(self.sampler.output/'receiver'/(phase+'.json'),value)
        except BaseException:self.failed=True;raise
    def close(self):
        if self.child is not None:
            forced=False
            try:
                self.stop.touch(exist_ok=False);self.child.wait(timeout=2)
            except BaseException as error:
                forced=True
                # Only our exact Popen child, now in the observer's owned group.
                # An interrupted observer cleanup still reaps this PID; the
                # driver's group fallback covers an uncatchable observer death.
                self.child.kill();self.child.wait(timeout=2)
                if not isinstance(error,(OSError,subprocess.TimeoutExpired)):raise
            finally:
                code=self.child.returncode;self.child=None
                if self.log is not None:self.log.close();self.log=None
            require(self.failed or (code==0 and not forced),'receiver session failed at close; no fresh baseline')
            if not self.failed:
                value=decode(read_bytes(self.directory/'final.json',MAX_BODY,'receiver final cumulative report'),'receiver final cumulative report')
                validate_envelope(value,self.sampler.run_id,self.phase,self.names)
        if self.log is not None:self.log.close();self.log=None

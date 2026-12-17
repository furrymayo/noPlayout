"""M2 native-transfer evidence. Inventory and sampler vectors are not physical NDI proof."""
import hashlib
import json
import math
from pathlib import Path
import re

BASENAME='M5-native-check'
STEPS=('before','cancel','folder','zip','exists','reveal')

def destination(root,stamp):
    if not re.fullmatch(r'[A-Za-z0-9-]+',stamp):raise ValueError('invalid native destination id')
    base=root/'work/native-transfer';base.mkdir(parents=True,exist_ok=True)
    if base.resolve()!=base.absolute() or any(p.is_symlink() for p in (base,*base.parents)):raise ValueError('native destination contains a symlink')
    dest=base/stamp
    if dest.exists():raise ValueError('native destination must be fresh')
    dest.mkdir();return dest

def snapshot(root):
    result={};total=0
    for path in sorted(root.rglob('*')):
        name=path.relative_to(root).as_posix()
        if path.is_symlink() or any(part.startswith('.') for part in path.relative_to(root).parts):raise ValueError('symlink or staging residue in native destination')
        if len(result)>=10000:raise ValueError('native inventory too large')
        if path.is_dir():result[name]='directory';continue
        total+=path.stat().st_size
        if total>512*1024*1024:raise ValueError('native output exceeds inventory bound')
        digest=hashlib.sha256()
        with path.open('rb') as source:
            for block in iter(lambda:source.read(65536),b''):digest.update(block)
        result[name]=digest.hexdigest()
    return result

def judge_interval(rows,start,end,cadence_ms):
    reasons=[]
    samples=[r for r in rows if r.get('kind')=='sample']
    def fail(message):
        if message not in reasons:reasons.append(message)
    if not all(type(v) in (int,float) and math.isfinite(v) for v in (start,end,cadence_ms)) or not 0<=start<end or cadence_ms<=0:
        return dict(verdict='FAIL',reasons=['invalid interval/cadence'])
    if end-start<3*cadence_ms:
        return dict(verdict='FAIL',reasons=['interval too short to demonstrate continued native-operation progression'])
    before=[r for r in samples if r.get('atMs',float('inf'))<=start]
    after=[r for r in samples if r.get('atMs',-1)>=end]
    if not before or not after:return dict(verdict='FAIL',reasons=['samples do not bracket the whole open-operation interval'])
    selected=[before[-1]]+[r for r in samples if start<r.get('atMs',-1)<end]+[after[0]]
    last_time=selected[0]['atMs'];last={k:selected[0].get(k) for k in ('paints','takeSeq')};changed={k:start for k in last};advances={k:0 for k in last};peak_rtt=0;peak_gap=0
    for row in selected:
        for key in ('atMs','apiRttMs','paints','takeSeq'):
            if type(row.get(key)) not in (int,float) or not math.isfinite(row[key]) or row[key]<0:fail('missing or invalid '+key)
        if reasons:break
        now=row['atMs'];gap=now-last_time;peak_gap=max(peak_gap,gap);peak_rtt=max(peak_rtt,row['apiRttMs'])
        if gap<0 or gap>cadence_ms:fail('API/sample gap exceeds declared normal cadence')
        if row['apiRttMs']>cadence_ms or row.get('takeAckMs',0)>cadence_ms:fail('API round-trip exceeds declared normal cadence')
        for key in last:
            if row[key]<last[key]:fail(key+' reset during native operation')
            if row[key]>last[key]:
                if min(end,now)-changed[key]>cadence_ms:fail(key+' progression gap exceeds declared normal cadence')
                if start<now<=end:
                    changed[key]=now;advances[key]+=1
            elif min(end,now)-changed[key]>cadence_ms:fail(key+' stopped during native operation')
            last[key]=row[key]
        last_time=now
    for key in last:
        if not advances[key]:fail('no '+key+' progression across native operation')
    return dict(verdict='FAIL' if reasons else 'PASS',reasons=reasons,samples=len(selected),
                startMs=start,endMs=end,normalCadenceMs=cadence_ms,maxApiRttMs=peak_rtt,maxSampleGapMs=peak_gap,
                evidence='API responses, committed loaded takes and renderer paint counter; not independent NDI pixels')

class Audit:
    def __init__(self,dest,record):self.dest=dest;self.record=record;self.original=None;self.completed=None;self.steps=[]
    def check(self,request):
        if set(request)!={'requestId','op','writingSeen','namedExists'} or request['op'] not in STEPS or type(request['requestId']) is not int:raise ValueError('invalid native checkpoint')
        op=request['op'];current=snapshot(self.dest)
        if len(self.steps)>=len(STEPS) or op!=STEPS[len(self.steps)]:raise ValueError('native checkpoint order differs')
        if op=='before':
            if current:raise ValueError('native destination is not empty')
            self.original=current
        elif op=='cancel':
            if current!=self.original or request['writingSeen'] is not False:raise ValueError('cancel fetched/entered write phase or changed destination')
        elif op=='folder':
            if request['writingSeen'] is not True:raise ValueError('native folder write phase missing')
            folder=self.dest/BASENAME
            if not folder.is_dir() or len(list(folder.glob('*.ograf.json')))!=1:raise ValueError('complete native folder missing')
        elif op=='zip':
            if request['writingSeen'] is not True:raise ValueError('native ZIP write phase missing')
            import zipfile
            archive=self.dest/(BASENAME+'.zip')
            with zipfile.ZipFile(archive) as source:
                if source.testzip() is not None or len([n for n in source.namelist() if n.endswith('.ograf.json')])!=1:raise ValueError('invalid native ZIP')
            self.completed=current
        elif op=='exists':
            if request['namedExists'] is not True or current!=self.completed:raise ValueError('repeat lacks named exists result or original changed')
        elif op=='reveal':
            if current!=self.completed:raise ValueError('Reveal modified exported originals')
        self.steps.append(op);result=dict(step=op,verdict='PASS',inventory=current)
        self.record(result);return True

INSTRUCTIONS='Prepare the isolated M5 test show with two test graphics at distinct Take IDs. Select a saved graphic in Edit. Leave it selected; the compiled native scenario will open Export, prepare it and exercise Cancel/Folder/ZIP/repeat/Reveal. Press Enter when ready, or type cancel: '

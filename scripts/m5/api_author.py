#!/usr/bin/env python3
"""Author M5 through production Edit HTTP, not imported/prewritten Designed documents.
API evidence is not Tauri gesture or physical NDI qualification. No product adapters.
"""
import argparse
import base64
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import re
import selectors
import signal
import socket
import subprocess
import sys
import time
import urllib.error
import urllib.request
import uuid
import zipfile
import io
from typing import Any

FIXTURES=('F1','F2','F3','F4','F5','F6','F7','F4-linked')
RASTER=dict(width=1920,height=1080,frameRate=dict(numerator=60000,denominator=1001))

def build_document(fixture,font,assets) -> dict[str,Any]:
    if fixture not in FIXTURES:raise ValueError('unknown compiled fixture')
    d:dict[str,Any]=dict(formatVersion=1,id='m5-'+fixture.lower()+'-'+uuid.uuid4().hex,name='M5-'+fixture,raster=RASTER,
           elements=[],fields=[],segments=[dict(id='in',kind='in',durationMs=1000,tracks=[]),dict(id='out',kind='out',durationMs=1000,tracks=[])],updateTransitions=[],actions=[],assets={},fonts=[])
    def element(kind,id,x=600,y=200,w=480,h=100,**props) -> dict[str,Any]:
        t=dict(x=x,y=y,width=w,height=h,opacity=1,rotation=0,anchorX=0,anchorY=0,blend='normal')
        e:dict[str,Any]=dict(kind=kind,id=id,name=id,transform=t,bindings={},properties=props);d['elements'].append(e);return e
    def rect(id,x=600,y=200,w=480,h=100):return element('rectangle',id,x,y,w,h,fill=dict(kind='solid',colour='#204060'),border=dict(colour='#00ff00',width=0),radius=0)
    def style():
        if not d['fonts']:d['fonts'].append(font)
        return dict(font=dict(hash=font['hash'],family=font['family']),fontSize=50,fontWeight=600,tracking=0,align='left',shrinkToFit=True,overflow='clip',colour='#ffffff')
    def text(id,value,x=600,y=200):return element('text',id,x,y,text=value,style=style())
    def field(kind,id,value,**extra):
        f=dict(kind=kind,id=id,label=id,required=False,default=value,**extra)
        if kind=='text':f['multiline']=False
        d['fields'].append(f);return f
    def image(id,fit='contain',x=600,y=200):
        for a in assets:d['assets'][a['hash']]=a['asset']
        return element('image',id,x,y,assetHash=assets[0]['hash'],fit=fit)
    def track(id,prop,a,b,ease='linear',duration=1000):return dict(elementId=id,property=prop,keyframes=[dict(timeMs=0,value=a,easing=dict(kind=ease)),dict(timeMs=duration,value=b,easing=dict(kind='linear' if isinstance(b,(int,float)) and not isinstance(b,bool) else 'snap'))])
    if fixture=='F1':
        rect('flat');gradient=rect('gradient',y=350);gradient['properties']['fill']=dict(kind='linear',angle=45,stops=[dict(offset=0,colour='#ff0000'),dict(offset=1,colour='#0000ff')])
        border=rect('border',y=500);border['properties']['border']['width']=8;border['properties']['radius']=32
        element('group','mask',650,650,200,100,mask='rectangle');child=rect('masked',x=-50,y=0);child['parentId']='mask'
    elif fixture=='F2':
        for id,align,y in [('left','left',200),('center','center',350),('right','right',500)]:
            e=text(id,'Player Name',y=y);e['properties']['style'].update(align=align,tracking=4)
        e=text('shrink','1234567890123456789012345678901234567890',y=650);e['transform']['width']=519.5;e['properties']['style']['overflow']='ellipsis'
    elif fixture=='F3':
        for id,fit,x,y in [('contain','contain',600,200),('cover','cover',1050,200),('stretch','stretch',600,400)]:image(id,fit,x,y)
        e=image('live',x=1050,y=400);field('image','image',assets[0]['hash']);e['bindings']['assetHash']=dict(fieldId='image')
    elif fixture in ('F4','F4-linked'):
        if fixture=='F4':
            d['segments'][0]['durationMs']=65000
            for id,direction,display,initial,y in [('up','up','m:ss',0,200),('down','down','m:ss',120000,350),('tenths','down','ss.t',120000,500)]:
                element('clock',id,y=y,style=style(),direction=direction,display=display,source='internal',initialMs=initial,running=False)
                d['segments'][0]['tracks'].append(dict(elementId=id,property='running',keyframes=[dict(timeMs=0,value=True,easing=dict(kind='snap'))]))
        id='clockValueSeconds' if fixture=='F4-linked' else 'clockValueMs';field('number',id,65 if fixture=='F4-linked' else 65000)
        element('clock','data',y=650,style=style(),direction='down',display='m:ss',source='data',initialMs=0,running=False,valueField=id,valueUnit='s' if fixture=='F4-linked' else 'ms')
    elif fixture=='F5':
        e=text('textElement','Text');field('text','text','Player Name');e['bindings']['text']=dict(fieldId='text')
        field('number','number',500);e['bindings']['width']=dict(fieldId='number')
        field('boolean','boolean',False);e['bindings']['shrinkToFit']=dict(fieldId='boolean')
        field('colour','colour','#00ffff');e['bindings']['colour']=dict(fieldId='colour')
        e=text('choiceText','Choice',y=400);field('choice','choice','option1',choices=[dict(value='option1',label='Option 1'),dict(value='option2',label='Option 2')]);e['bindings']['text']=dict(fieldId='choice')
        e=text('listText','List',y=600);field('list','list',[''],items=dict(kind='text',multiline=False));e['bindings']['text']=dict(fieldId='list',index=0)
        e=image('imageElement',x=1100,y=500);field('image','image',assets[0]['hash']);e['bindings']['assetHash']=dict(fieldId='image')
    elif fixture=='F6':
        rect('a',x=0);rect('b',x=0,y=400);e=text('message','Before',y=600);field('text','message','Before');e['bindings']['text']=dict(fieldId='message')
        d['segments'][1:1]=[dict(id='step1',kind='step',durationMs=1000,tracks=[]),dict(id='step2',kind='step',durationMs=1000,tracks=[])]
        for s in d['segments']:
            s['tracks']=[track('a','x',0,700,'ease-out'),track('b','x',0,700,'ease-in-out')]
        d['segments'][2]['tracks'][0]['keyframes'][0]['easing']=dict(kind='cubic-bezier',controlPoints=[0.25,0.1,0.25,1])
        d['updateTransitions']=[dict(fieldId='message',segmentId='step1',durationMs=300,tracks=[track('message','text','Before','After','snap',300)])]
        d['actions']=[dict(kind='jumpToSegment',id='jump',name='Jump to Step 2',segmentId='step2'),dict(kind='setField',id='set',name='Set message',fieldId='message',value='After')]
    elif fixture=='F7':
        rect('bar',600,800,1100,180)
        for id,value,y in [('name','Player Name',820),('role','Player Role',900)]:
            field('text',id,value);e=text(id+'Text',value,650,y);e['bindings']['text']=dict(fieldId=id)
        for e in d['elements']:e['transform']['opacity']=0
        d['segments'].insert(1,dict(id='step1',kind='step',durationMs=1000,tracks=[track('nameText','x',650,700,'ease-out')]))
        d['segments'][0]['tracks']=[track(id,'opacity',0,1) for id in ('bar','nameText','roleText')]
        d['segments'][-1]['tracks']=[track(id,'opacity',1,0) for id in ('bar','nameText','roleText')]
        d['actions']=[dict(kind='setField',id='changeRole',name='Change role',fieldId='role',value='Updated Role')]
    return d

def qualify(receipt):
    required={'documentCreate','previewLoad','documentSave','exportPrepare','artifactDownload','schemaReimport'}
    if receipt.get('evidence')!='real-edit-api' or receipt.get('schemaValidated') is not True or not required.issubset(receipt.get('operations',[])):
        raise ValueError('real API authoring and vendored-schema reimport proof required')
    return True

class ApiError(ValueError):pass
class Client:
    def __init__(self,port,token):self.port=port;self.origin='http://127.0.0.1:'+str(port);self.token=token;self.operations=[];self.profile=Path()
    def request(self,op,method,path,body=None,revision=None,raw=None,content_type=None) -> Any:
        if not path.startswith('/api/v1/'):raise ValueError('non-API resource refused')
        headers={'x-noplayout-token':self.token}
        if body is not None:raw=json.dumps(body).encode();content_type='application/json'
        if content_type:headers['content-type']=content_type
        if revision is not None:headers['If-Match']='"'+str(revision)+'"'
        request=urllib.request.Request(self.origin+path,data=raw,method=method,headers=headers)
        try:
            with urllib.request.urlopen(request,timeout=90) as response:
                data=response.read(128*1024*1024);media=response.headers.get('Content-Type','')
        except urllib.error.HTTPError as error:
            data=error.read(65536)
            try:problem=json.loads(data)
            except ValueError:problem={}
            safe=[{k:i.get(k) for k in ('reasonCode','where','schemaPath')} for i in problem.get('issues',[])]
            raise ApiError(op+' HTTP '+str(error.code)+' '+json.dumps(dict(title=problem.get('title'),issues=safe))) from None
        self.operations.append(op)
        return json.loads(data) if 'json' in media else data
    def upload(self,path):
        boundary='m5-'+uuid.uuid4().hex
        raw=(('--'+boundary+'\r\nContent-Disposition: form-data; name="file"; filename="input.png"\r\nContent-Type: image/png\r\n\r\n').encode()+path.read_bytes()+('\r\n--'+boundary+'--\r\n').encode())
        return self.request('assetUpload','POST','/api/v1/editor/assets',raw=raw,content_type='multipart/form-data; boundary='+boundary)

def wait_loaded(client,path,identity):
    deadline=time.monotonic()+15
    while time.monotonic()<deadline:
        client.request('previewRenew','POST',path+'/renew',dict(identity,kind='renew'))
        state=client.request('previewState','GET',path)
        if state['state'] in ('failed','stopped'):raise ApiError('preview did not load: '+state['state'])
        if state['state']=='running' and all(state.get(k)==identity[k] for k in ('requestId','editSequence','documentRevision')) and state.get('draftHash'):
            return state
        time.sleep(.1)
    raise ApiError('preview first identified paint not observed within native-suite startup bound')

def stop_viewer(child):
    if child is None:return
    if child.poll() is None:child.terminate()
    try:child.wait(timeout=5)
    except subprocess.TimeoutExpired:child.kill();child.wait()
    if child.stdout:child.stdout.close()

def start_viewer(client,lease,out):
    with (out/'viewer.log').open('xb') as log:
        child=subprocess.Popen(['node',str(Path(__file__).with_name('api-viewer.mjs')),str(client.port),str(client.profile),lease,'0',str(out/'frames.jsonl')],stdout=subprocess.PIPE,stderr=log)
    try:
        assert child.stdout is not None
        ready=selectors.DefaultSelector();ready.register(child.stdout,selectors.EVENT_READ)
        try:
            if not ready.select(15) or child.stdout.readline().strip()!=b'READY':raise ApiError('real editor frame viewer did not connect')
        finally:ready.close()
        return child
    except BaseException:stop_viewer(child);raise

def engine_args(binary):return [str(binary)]

def reference_points(fixture) -> list[dict[str,Any]]:
    if fixture=='F7':
        return [dict(name=n,segment=s,timeMs=t,visible=v,role=role) for n,s,t,v,role in [
            ('empty','in',0,False,'Player Role'),('load','in',0,False,'Player Role'),
            ('play','in',1000,True,'Player Role'),('step','step1',1000,True,'Player Role'),
            ('update','step1',1000,True,'Remote Role'),('action','step1',1000,True,'Updated Role'),
            ('stop','out',1000,False,'Updated Role'),('clear','in',0,False,'Player Role')]]
    if fixture=='F6':return [dict(name=s+'-'+str(t),segment=s,timeMs=t) for s in ('in','step1','step2','out') for t in (0,250,500,750,1000)]
    if fixture=='F4':return [dict(name='clock-'+str(t),segment='in',timeMs=t) for t in (0,10000,65000)]
    if fixture=='F3':return [dict(name='in-end',segment='in',timeMs=1000),dict(name='image-live',segment='in',timeMs=1000,field='image')]
    if fixture=='F5':
        return [dict(name='in-end',segment='in',timeMs=1000)]+[
            dict(name='field-'+field,segment='in',timeMs=1000,field=field,data=data) for field,data in [
                ('text',dict(text='Changed Player')),('number',dict(number=640)),
                ('boolean',dict(text='1234567890123456789012345678901234567890',boolean=True)),
                ('colour',dict(colour='#ffff00')),('choice',dict(choice='option2')),
                ('list',dict(list=['Changed list'])),('image',{})]]
    return [dict(name='in-end',segment='in',timeMs=1000)]

def capture_references(client,path,identity,doc,out,fixture):
    destination=out/'refs';destination.mkdir();rows=[]
    defaults={f['id']:f['default'] for f in doc['fields']}
    for point in reference_points(fixture):
        data=dict(defaults)
        data.update(point.get('data',{}))
        if point.get('field')=='image':data['image']=next(h for h in doc['assets'] if h!=defaults['image'])
        if 'role' in point:data['role']=point['role']
        common=dict(identity,requestId='ref-'+point['name'])
        if data:client.request('previewSetData','POST',path+'/data',dict(common,kind='setData',data=data))
        captured=client.request('previewCapture','POST',path+'/capture',dict(common,kind='capture',format='png',clean=True,segmentId=point['segment'],timeMs=point['timeMs']))
        if captured['requestId']!=common['requestId'] or captured['draftHash']!=identity['draftHash'] or captured['segmentId']!=point['segment'] or captured['timeMs']!=point['timeMs'] or captured['clean'] is not True:raise ValueError('capture identity differs from requested reference')
        png=client.request('captureDownload','GET',captured['downloadUrl'])
        if hashlib.sha256(png).hexdigest()!=captured['hash'] or png[:8]!=b'\x89PNG\r\n\x1a\n' or (int.from_bytes(png[16:20],'big'),int.from_bytes(png[20:24],'big'))!=(1920,1080):raise ValueError('reference PNG/hash/raster mismatch')
        file='refs/'+point['name']+'.png';(out/file).write_bytes(png)
        rows.append(dict(point,data=data,png=file,identity=captured))
    if len({r['identity']['captureId'] for r in rows})!=len(rows):raise ValueError('capture result reused')
    (out/'references.json').write_text(json.dumps(rows,indent=2)+'\n');return rows

@contextmanager
def engine(root,profile,log_path):
    profile.mkdir(parents=True,exist_ok=False)
    env={k:v for k,v in os.environ.items() if not k.startswith('NOPLAYOUT_')}
    binary=root/'target/debug'
    env.update(NOPLAYOUT_DATA_DIR=str(profile),NOPLAYOUT_HOST_DIR=str(root/'web/dist/host'),NOPLAYOUT_RENDERER=str(binary/'noplayout-renderer.app/Contents/MacOS/noplayout-renderer'),NOPLAYOUT_OUTPUT=str(binary/'noplayout-output'),TMPDIR=os.environ['TMPDIR'])
    from run import test_settings
    with socket.socket() as reserve:reserve.bind(('127.0.0.1',0));port=reserve.getsockname()[1]
    settings=test_settings(root/'scripts/lib/show-kit.py',port)
    settings['channels']=settings['channels'][:1];settings['channels'][0]['ndi']['enabled']=False
    (profile/'settings.json').write_text(json.dumps(settings))
    with log_path.open('xb') as log,subprocess.Popen(engine_args(binary/'noplayout-engine'),stdout=log,stderr=log,env=env,start_new_session=True) as child:
        try:
            deadline=time.monotonic()+60
            token_path=profile/'engine.token'
            while time.monotonic()<deadline:
                if child.poll() is not None:raise ValueError('owned ordinary engine exited during startup')
                if token_path.is_file():
                    client=Client(port,token_path.read_text().strip());client.profile=profile
                    try:
                        health=client.request('health','GET','/api/v1/health')
                        if health['engine']['pid']!=child.pid:raise ValueError('ordinary engine identity mismatch')
                        break
                    except (urllib.error.URLError,ApiError):pass
                time.sleep(.1)
            else:raise ValueError('owned API not ready')
            yield client
        finally:
            # Only the group born in this Popen, never discovered/live processes.
            try:os.killpg(child.pid,signal.SIGTERM)
            except ProcessLookupError:pass
            try:child.wait(timeout=15)
            except subprocess.TimeoutExpired:
                os.killpg(child.pid,signal.SIGKILL);child.wait()

def author(client,validator,doc,out,fixture):
    out.mkdir();start=len(client.operations);base='/api/v1/editor'
    resource=client.request('documentCreate','POST',base+'/documents',dict(document=doc))
    assert resource['revision']==0 and resource['id']==doc['id']
    lease=client.request('previewStart','POST',base+'/preview/leases',dict(sourceKind='designed',documentId=doc['id'],documentRevision=0,requestId='start',editSequence=1,raster=doc['raster']))
    path=base+'/preview/leases/'+lease['leaseId'];identity=dict(leaseId=lease['leaseId'],documentRevision=0,requestId='load',editSequence=1)
    viewer=None
    try:
        viewer=start_viewer(client,lease['leaseId'],out)
        client.request('previewLoad','POST',path+'/load',dict(identity,kind='load',document=doc))
        loaded=wait_loaded(client,path,identity)
        (out/'loaded.json').write_text(json.dumps(loaded,indent=2)+'\n')
        references=capture_references(client,path,dict(identity,draftHash=loaded['draftHash']),doc,out,fixture)
        saved=client.request('documentSave','PUT',base+'/documents/'+doc['id'],doc,revision=0)
        assert saved['revision']==1
        job=client.request('exportPrepare','POST',base+'/documents/'+doc['id']+'/export',dict(documentRevision=1,requestId='export',allowFontFallback=False),revision=1)
        deadline=time.monotonic()+90
        while 'artifact' not in job or not job['artifact']:
            if any(v=='fail' for v in job['checklist'].values()):raise ApiError('export checklist failed '+json.dumps(job['issues']))
            if time.monotonic()>deadline:raise ValueError('export operation bound exceeded')
            time.sleep(.1);job=client.request('exportState','GET',base+'/exports/'+job['jobId'])
        data=client.request('artifactDownload','GET',job['artifact']['downloadUrl'])
        assert hashlib.sha256(data).hexdigest()==job['artifact']['hash']
        archive=out/'export.zip';archive.write_bytes(data)
        with zipfile.ZipFile(io.BytesIO(data)) as z:
            names=z.namelist();manifests=[n for n in names if n.endswith('.ograf.json')];assert len(manifests)==1
            manifest=json.loads(z.read(manifests[0]));document_text=z.read('noplayout.designed.json').decode()
            files=[dict(path=n,bytesBase64=base64.b64encode(z.read(n)).decode()) for n in names if not n.endswith('/')]
        imported=validator.request('schemaReimport','POST',base+'/import/folder',dict(kind='folder',files=files))
        if imported.get('issues') or len(imported['rows'])!=1:raise ValueError('export failed production vendored-v1 validation/reimport')
        resource2=validator.request('documentGet','GET',base+'/documents/'+doc['id'])
        assert resource2['document']['fields']==saved['document']['fields']
        receipt:dict[str,Any]=dict(evidence='real-edit-api',schemaValidated=True,operations=client.operations[start:]+['schemaReimport'],exportSha256=hashlib.sha256(data).hexdigest(),documentId=doc['id'],revision=1,manifest=manifest)
        from registry import entry_from_export
        receipt['identityRegistryEntry']=entry_from_export(fixture,receipt,data)
        qualify(receipt);(out/'receipt.json').write_text(json.dumps(receipt,indent=2)+'\n')
        if fixture=='F7':
            source_head=subprocess.check_output(['git','-C',str(Path(__file__).resolve().parents[2]),'rev-parse','HEAD'],text=True).strip()
            expected=dict(fixture='M5-F7',sourceHead=source_head,authoringEvidence='real-edit-api',schemaValidated=True,operations=receipt['operations'],exportSha256=receipt['exportSha256'],graphicId=manifest['id'],data={f['id']:f['default'] for f in doc['fields']},update=dict(role='Remote Role'),actionId='changeRole',
                          stages=[dict(name=r['name'],png=r['png'],region=[600,800,1100,180],visible=r['visible'],captureIdentity=r['identity']) for r in references])
            (out/'F7-expectations.json').write_text(json.dumps(expected,indent=2)+'\n')
        return dict(receipt=receipt,payload=dict(manifest=manifest,documentText=document_text,inventory=names),identity=dict(identity,draftHash=loaded['draftHash']),previewPath=path)
    finally:
        primary=sys.exc_info()[0] is not None
        try:
            try:client.request('previewStop','POST',path+'/stop',dict(identity,kind='stop'))
            except ApiError:
                if not primary:raise
        finally:stop_viewer(viewer)

def main():
    parser=argparse.ArgumentParser();parser.add_argument('--output',type=Path,required=True);parser.add_argument('--fixtures',default=','.join(FIXTURES));args=parser.parse_args()
    root=Path(__file__).resolve().parents[2];out=args.output;out.mkdir(parents=True,exist_ok=False)
    scratch=Path(os.environ['TMPDIR'])/('m5-api-'+uuid.uuid4().hex);scratch.mkdir()
    results=[]
    with engine(root,scratch/'author',scratch/'author.log') as client,engine(root,scratch/'validator',scratch/'validator.log') as validator:
        fonts=client.request('fontsList','GET','/api/v1/editor/fonts')
        font=next(f for f in fonts if f['hash']=='86577cb32f8abe3673db53ca0f4221e6856751a4f6730c867e00f720f8bb1fc5')
        assets=[client.upload(root/'fixtures/designed/acceptance/inputs'/name) for name in ('image-a.png','image-b.png')]
        for fixture in args.fixtures.split(','):
            row=dict(fixture=fixture,status='FAIL')
            try:
                evidence=author(client,validator,build_document(fixture,font,assets),out/fixture,fixture)
                checked=subprocess.run(['node',str(root/'scripts/m5/export-check.mjs'),fixture],input=json.dumps(evidence['payload']),text=True,capture_output=True,check=True)
                (out/fixture/'readback.json').write_text(checked.stdout);row.update(status='PASS',exportSha256=evidence['receipt']['exportSha256'])
            except (ValueError,AssertionError,subprocess.SubprocessError,urllib.error.URLError) as error:
                row['reason']=str(error);results.append(row);break # Product/authorship gaps STOP, not patched or waived.
            results.append(row)
    report:dict[str,Any]=dict(evidence='real-edit-api; not Tauri gestures or physical NDI acceptance',head=subprocess.check_output(['git','-C',str(root),'rev-parse','HEAD'],text=True).strip(),fixtures=results)
    (out/'result.json').write_text(json.dumps(report,indent=2)+'\n')
    if len(results)==len(FIXTURES) and all(r['status']=='PASS' for r in results):
        from registry import write_from_run
        report['identityRegistry']=write_from_run(out)
        (out/'result.json').write_text(json.dumps(report,indent=2)+'\n')
    print(json.dumps(report,indent=2))
    return 0 if len(results)==len(args.fixtures.split(',')) and all(r['status']=='PASS' for r in results) else 1
if __name__=='__main__':raise SystemExit(main())

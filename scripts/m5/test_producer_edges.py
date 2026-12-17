"""Real Client/real owned-process UNIT controls. No live engines, SDK or qualifying pixels."""
import hashlib,json,os,signal,sys,tempfile,time,unittest,urllib.parse
from pathlib import Path

from unittest.mock import patch
import api_author
import receiver_adapter as adapter
from test_manifest_reader import Response
from test_producer_lifecycle import driver


class ClientBoundary(unittest.TestCase):
    def test_real_client_serializes_loaded_hash_and_no_data_behavior_is_unchanged(self):
        png=b'\x89PNG\r\n\x1a\nUNIT-only';calls=[]
        def transport(request,**kwargs):
            path=urllib.parse.urlsplit(request.full_url).path
            body=json.loads(request.data) if request.data is not None else None
            calls.append((request.get_method(),path,body))
            if path.endswith('/documents/unit'):value=dict(revision=1,document=dict(id='unit',raster={}))
            elif path.endswith('/leases'):value=dict(leaseId='unit')
            elif path.endswith('/data'):
                assert body is not None
                if body['draftHash']!='loaded-native-hash':raise AssertionError('wrong loaded hash')
                value=dict(state='running',draftHash='loaded-native-hash',applied=body['data'])
            elif path.endswith('/capture'):value=dict(m5IdentityAction=37,hash=hashlib.sha256(png).hexdigest(),downloadUrl='/api/v1/UNIT-artifact')
            elif path.endswith('/UNIT-artifact'):
                response=Response(png,request.full_url);response.headers['Content-Type']='image/png';return response
            elif path.endswith('/leases/unit'):value=dict(state='running',requestId='load',editSequence=1,documentRevision=1,draftHash='loaded-native-hash')
            else:value={}
            return Response(json.dumps(value).encode(),request.full_url)
        with tempfile.TemporaryDirectory() as tmp,patch.object(adapter,'quiet'),patch.object(adapter,'check_disk'),patch('api_author.start_viewer',return_value=None),patch('urllib.request.urlopen',side_effect=transport):
            root=Path(tmp);manifest=dict(v_noplayout_designed=dict(documentId='unit',documentRevision=1))
            self.assertEqual(adapter.editor_capture(api_author.Client(1,'unit-only'),root,manifest,'in',1,data={'role':'Changed'}),37)
            receipt=json.loads((root/'editor-data-receipt.json').read_text())
            self.assertEqual(receipt['request']['draftHash'],'loaded-native-hash')
            self.assertEqual(receipt['response']['applied'],{'role':'Changed'})
            out=root/'no-data';out.mkdir();calls.clear();client=api_author.Client(1,'unit-only')
            self.assertEqual(adapter.editor_capture(client,out,manifest,'in',1,data=None),37)
            self.assertFalse((out/'editor-data-receipt.json').exists())
            self.assertEqual(client.operations,['editorDocument','editorStart','editorLoad','previewRenew','previewState','captureAtDecodedTime','captureArtifact','editorStop'])
            base='/api/v1/editor';lease=base+'/preview/leases/unit'
            identity=dict(leaseId='unit',documentRevision=1,requestId='load',editSequence=1)
            self.assertEqual(calls,[
                ('GET',base+'/documents/unit',None),
                ('POST',base+'/preview/leases',dict(sourceKind='designed',documentId='unit',documentRevision=1,requestId='start',editSequence=1,raster={})),
                ('POST',lease+'/load',dict(identity,kind='load',document=dict(id='unit',raster={}))),
                ('POST',lease+'/renew',dict(identity,kind='renew')),
                ('GET',lease,None),
                ('POST',lease+'/capture',dict(identity,draftHash='loaded-native-hash',requestId='capture',kind='capture',format='png',clean=True,segmentId='in',timeMs=1/1000)),
                ('GET','/api/v1/UNIT-artifact',None),
                ('POST',lease+'/stop',dict(identity,kind='stop')),
            ])


def exists(pid):
    try:os.kill(pid,0);return True
    except ProcessLookupError:return False


class ProcessCleanup(unittest.TestCase):
    def test_stalled_term_resistant_native_child_cannot_outlive_owned_observer_group(self):
        co=driver();stream=None;native_pid=None
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp).resolve();out=root/'results/unit';out.mkdir(parents=True)
            helper=root/'bin/tests/m5_coload_transport';helper.parent.mkdir(parents=True)
            helper.write_text('#!'+sys.executable+'\nimport json,os,signal,time\nfrom pathlib import Path\nsignal.signal(signal.SIGTERM,signal.SIG_IGN)\nroot=Path(os.environ["NOPLAYOUT_M5_COLOAD_PLAN"]).parent\n(root/"UNIT-child.pid").write_text(str(os.getpid()))\n(root/"ready.json").write_text(json.dumps({"status":"PASS"}))\nwhile True: time.sleep(.05)\n');helper.chmod(0o755)
            (root/'inventory.json').write_text(json.dumps({'bin/tests/m5_coload_transport':hashlib.sha256(helper.read_bytes()).hexdigest()}))
            health=dict(channels=[dict(format=dict(width=1920,height=1080,rate_num=60000,rate_den=1001),ndi=dict(enabled=True,layout='fill_alpha',fill_type='unshaped',senders=[dict(kind='fill_alpha',name='NOPLAYOUT M5 UNIT '+str(i))])) for i in (0,1)])
            wrapper=root/'UNIT-observer.py'
            wrapper.write_text('import sys,signal\nfrom pathlib import Path\nsys.path.insert(0,'+repr(str(Path(__file__).parent))+')\nimport observer,coload_receiver\nclass Sampler:\n def __init__(self,kit,profile,output,run_id,**kw): self.kit=Path(kit);self.profile=Path(profile);self.output=Path(output);self.run_id=run_id\n def identity(self,pid): return "UNIT"\nobserver.Sampler=Sampler\ncoload_receiver.health_read=lambda profile: ('+repr(health)+',1)\ndef interrupted(*args): raise observer.ObservationError("UNIT interrupted observer")\nsignal.signal(signal.SIGTERM,interrupted)\ntry: sys.exit(observer.main())\nexcept observer.ObservationError: sys.exit(1)\n')
            config=out/'observer.json';config.write_text(json.dumps(dict(kit=str(root),profile=str(root/'work/profiles/UNIT'),output=str(out),runId='UNIT-group',receiverProducer=True)))
            (out/'receiver').mkdir()
            try:
                stream=co.ObserverStream([sys.executable,str(wrapper),'--config',str(config),'--stream','--producer-ready'],out)
                native_pid=int((out/'receiver/session/UNIT-child.pid').read_text())
                self.assertTrue(exists(native_pid));code=stream.close()
                deadline=time.monotonic()+2
                while exists(native_pid) and time.monotonic()<deadline:time.sleep(.02)
                self.assertFalse(exists(native_pid),'owned native helper survived observer close')
                with self.assertRaises(ProcessLookupError):os.killpg(stream.child.pid,0)
                self.assertNotEqual(code,0,'forced native cleanup cannot become a passing receiver session')
                print('UNIT GREEN owned observer/native PID and group absent after stalled/TERM-resistant helper; forced close refuses PASS')
            finally:
                if stream is not None and stream.child.poll() is None:stream.close()
                if native_pid is not None and exists(native_pid):
                    os.kill(native_pid,signal.SIGKILL)
                    deadline=time.monotonic()+2
                    while exists(native_pid) and time.monotonic()<deadline:time.sleep(.02)


if __name__=='__main__':unittest.main()

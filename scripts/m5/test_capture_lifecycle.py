"""Fake-source lifecycle regression; generated metadata is not acceptance evidence."""
import hashlib,importlib,json,tempfile,unittest
from contextlib import contextmanager
from pathlib import Path
from unittest.mock import patch
from api_author import Client
from test_manifest_reader import Response

class SourceLifetimeTests(unittest.TestCase):
    def test_low_series_disk_stops_before_any_source_and_writes_complete_receipt(self):
        m=importlib.import_module('receiver_adapter')
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            with patch.object(m,'check_disk',side_effect=m.DiskStop(1,m.SERIES_MIN_FREE)),patch.object(m,'engine') as engine:
                with self.assertRaises(m.DiskStop):m.preflight(root,root,root,root,[])
            engine.assert_not_called();self.assertEqual(json.loads((root/'infra-stop.json').read_text())['verdict'],'INFRA_STOP_DISK')

    def test_dump_source_finishes_before_reference_and_reference_still_exists(self):
        m=importlib.import_module('receiver_adapter');events=[];state=dict(dumping=False,references=0,growth=0)
        entry=dict(fixture=1,documentId='unit',segments={'in':1})
        receipt=dict(documentId='unit',revision=1,exportSha256=hashlib.sha256(b'unit').hexdigest(),identityRegistryEntry=entry,manifest={'v_noplayout_designed':{'documentId':'unit','documentRevision':1}})
        document=dict(raster={'frameRate':{'numerator':60000,'denominator':1001}},segments=[dict(id='in',kind='in',durationMs=1000)])
        @contextmanager
        def fake_engine(binary,profile,registry,out,seed,**kwargs):
            dumping=kwargs.get('dumping',True);state['dumping']=dumping;events.append('dump-open' if dumping else 'reference-open')
            url='/library/'+'a'*64+'/manifest.ograf.json';imports=set();client=Client(1,'unit-only')
            def command(*args):
                if args[0]=='import':imports.add(url);return dict(contentHash='a'*64,manifestUrl=url)
                return dict(result={'statusCode':200})
            def transport(request,**kwargs):return Response(json.dumps(receipt['manifest']).encode(),request.full_url)
            reader=m._manifest_reader('http://127.0.0.1:2',client.token,imports)
            try:
                with patch('urllib.request.OpenerDirector.open',side_effect=transport):yield client,m.Control(command,lambda body:None,reader)
            finally:state['dumping']=False;events.append('dump-closed' if dumping else 'reference-closed')
        def sample(case,*args,**kwargs):
            events.append('sample');kwargs['before_play']();(case/'target-00').mkdir();(case/'dump').mkdir();(case/'dump/raw').write_bytes(b'original')
            (case/'entry-receipt.json').write_text(json.dumps({'unit':True}))
            return dict(dispatched={'seq':2}),[dict(directory='target-00',targetUs=1000000,decoded=dict(fixture=1,revision=1,action=2,segment=1,timeUs=1000000),nextTargetUs=None,firstPaintOffsetUs=0)]
        def reference(client,destination,*args):
            events.append('reference');state['references']+=1
            if state['dumping']:
                state['growth']+=len(b'unwanted');(destination.parent/'dump/raw').write_bytes(b'originalunwanted')
            (destination/'editor.png').write_bytes(b'unit reference only');return 1
        def compact(path):
            events.append('compact');self.assertFalse(state['dumping']);return dict(verdict='PASS',bytesBefore=8,bytesAfter=8)
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp);auth=root/'auth';(auth/'F1').mkdir(parents=True);out=root/'series';out.mkdir()
            (auth/'identity-registry.json').write_text(json.dumps({'documents':[entry]}));(auth/'F1/receipt.json').write_text(json.dumps(receipt));(auth/'F1/export.zip').write_bytes(b'unit')
            with patch.object(m,'engine',fake_engine),patch.object(m,'positive_document',return_value=document),patch.object(m,'build_bridge',return_value=Path('unit')),patch.object(m,'natural_samples',side_effect=sample),patch.object(m,'editor_capture',side_effect=reference),patch.object(m,'bridge',return_value={'verdict':'PASS'}),patch.object(m,'compact_dump',side_effect=compact,create=True),patch.object(m,'check_disk',return_value={'availableBytes':120*1024**3},create=True),patch.object(m,'quiet'):
                rows=m.preflight(auth,root/'seed',Path('unit'),out,['F1'])
            self.assertEqual(state['growth'],0,'no raw writes may continue into reference work')
            self.assertEqual((out/'F1/in/dump/raw').read_bytes(),b'original')
            self.assertLess(events.index('dump-closed'),events.index('reference'))
            self.assertIn('reference-open',events);self.assertEqual(state['references'],1);self.assertEqual(len(rows),1)

"""Fake-source setup regression; no generated pixels qualify acceptance."""
import copy,hashlib,importlib,json,tempfile,unittest
from contextlib import contextmanager
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

class ReferenceSetupTests(unittest.TestCase):
    def exercise(self,fault=None):
        m=importlib.import_module('receiver_adapter');state=dict(imports=0,captures=0,judges=0)
        manifest={'v_noplayout_designed':dict(documentId='unit',documentRevision=1,documentHash='c'*64),'id':'unit'}
        raw=b'unit archive';entry=dict(fixture=1,documentId='unit',segments={'in':1})
        cert=dict(documentId='unit',revision=1,exportSha256=hashlib.sha256(raw).hexdigest(),identityRegistryEntry=entry,manifest=manifest)
        doc=dict(raster={'frameRate':{'numerator':60000,'denominator':1001}},segments=[dict(id='in',kind='in',durationMs=1000)])
        @contextmanager
        def source(binary,profile,registry,out,seed,**kwargs):
            reference=not kwargs.get('dumping',True)
            def ctl(*args):
                if args[0]=='import':
                    if reference:state['imports']+=1
                    if reference and fault=='missing':return None
                    digest=('b' if reference and fault=='wrong-zip' else 'a')*64
                    return dict(contentHash=digest,manifestUrl='/library/'+digest+'/manifest.ograf.json')
                return dict(result={'statusCode':200})
            def readback(*args):
                found=copy.deepcopy(manifest)
                if fault=='wrong-document':found['v_noplayout_designed']['documentId']='other'
                if fault=='wrong-revision':found['v_noplayout_designed']['documentRevision']=2
                return found
            yield SimpleNamespace(request=readback),ctl
        def sample(case,*args,**kwargs):
            kwargs['before_play']();(case/'target-00').mkdir();(case/'entry-receipt.json').write_text('{}')
            return dict(dispatched={'seq':2}),[dict(directory='target-00',targetUs=1000000,decoded=dict(fixture=1,revision=1,action=2,segment=1,timeUs=1000000),nextTargetUs=None,firstPaintOffsetUs=0)]
        def editor(client,destination,*args):
            state['captures']+=1
            self.assertEqual(state['imports'],1,'cold reference must import before first reference')
            return 1
        def judge(*args):state['judges']+=1;return {'verdict':'PASS'}
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp);auth=root/'auth';(auth/'F1').mkdir(parents=True);out=root/'run';out.mkdir()
            (auth/'F1/receipt.json').write_text(json.dumps(cert));(auth/'F1/export.zip').write_bytes(raw);(auth/'identity-registry.json').write_text(json.dumps({'documents':[entry]}))
            with patch.object(m,'engine',source),patch.object(m,'positive_document',return_value=doc),patch.object(m,'build_bridge',return_value=Path('unit')),patch.object(m,'natural_samples',side_effect=sample),patch.object(m,'editor_capture',side_effect=editor),patch.object(m,'bridge',side_effect=judge),patch.object(m,'check_disk',return_value={'availableBytes':120*1024**3}),patch.object(m,'quiet'):
                if fault:
                    with self.assertRaisesRegex(RuntimeError,'HARNESS_SETUP_STOP'):m.preflight(auth,root,root,out,['F1'])
                    self.assertEqual(state['captures'],0);self.assertEqual(state['judges'],0)
                    self.assertEqual(json.loads((out/'harness-setup-stop.json').read_text())['verdict'],'HARNESS_SETUP_STOP')
                    self.assertFalse((out/'preflight.json').exists())
                else:
                    rows=m.preflight(auth,root,root,out,['F1']);self.assertEqual(len(rows),1)
                    setup=json.loads((out/'F1/in/reference-source/setup-binding-receipt.json').read_text())
                    self.assertEqual(setup['archiveSha256'],cert['exportSha256']);self.assertEqual(setup['documentId'],'unit');self.assertEqual(setup['revision'],1)
                    self.assertEqual(json.loads((out/'F1/in/reference-source/import-receipt.json').read_text())['contentHash'],'a'*64)
                    self.assertEqual(state,dict(imports=1,captures=1,judges=1))
    def test_missing_import_stops_before_reference_or_pixel_judge(self):self.exercise('missing')
    def test_wrong_zip_import_stops_before_reference_or_pixel_judge(self):self.exercise('wrong-zip')
    def test_wrong_document_stops_before_reference_or_pixel_judge(self):self.exercise('wrong-document')
    def test_wrong_revision_stops_before_reference_or_pixel_judge(self):self.exercise('wrong-revision')
    def test_certified_import_still_produces_editor_reference(self):self.exercise()

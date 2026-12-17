"""UNIT real-shaped receipts/owned fake sources; never captured-pixel acceptance."""
from contextlib import contextmanager
import copy,hashlib,json,tempfile,unittest,zipfile
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch
import capture_series as series
import receiver_adapter as adapter
from test_producer_plans import document

class SeriesLifecycle(unittest.TestCase):
    def fixture(self,root):
        doc=document('F1');raw=json.dumps(doc).encode();manifest=dict(v_noplayout_designed=dict(documentId=doc['id'],documentRevision=1,documentHash=hashlib.sha256(raw).hexdigest(),documentFile='noplayout.designed.json'))
        case=root/'auth/F1';case.mkdir(parents=True)
        with zipfile.ZipFile(case/'export.zip','x') as archive:
            archive.writestr('noplayout.designed.json',raw);archive.writestr('manifest.ograf.json',json.dumps(manifest))
        cert=dict(evidence='real-edit-api',schemaValidated=True,operations=['documentCreate','previewLoad','documentSave','exportPrepare','artifactDownload','schemaReimport'],documentId=doc['id'],revision=1,manifest=manifest,exportSha256=hashlib.sha256((case/'export.zip').read_bytes()).hexdigest(),identityRegistryEntry=dict(documentId=doc['id'],fixture=1,segments={'in':1,'out':2}))
        (case/'receipt.json').write_text(json.dumps(cert));(root/'auth/identity-registry.json').write_text(json.dumps(dict(documents=[cert['identityRegistryEntry']])))
        return cert
    def exercise(self,fault=None):
        events=[]
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp);cert=self.fixture(root);auth=root/'auth';out=root/'out';out.mkdir()
            prepared=series.certified_cases(auth,['F1'],adapter.phase_plans)
            @contextmanager
            def engine(binary,profile,registry,case,seed,**kw):
                program=kw.get('dumping',True);label='program' if program else 'editor'
                self.assertTrue((out/'series-plan.json').is_file());events.append(label+'-open')
                def ctl(*args):
                    if args[0]=='import':return dict(manifestUrl='/library/'+'a'*64+'/manifest.ograf.json',contentHash='a'*64)
                    return dict(dispatched={'seq':1},result={'seq':1,'statusCode':200})
                try:yield SimpleNamespace(),adapter.Control(ctl,lambda _:None,lambda _:cert['manifest'])
                finally:events.append(label+'-closed')
            @contextmanager
            def transport(*args,**kw):
                events.append('receiver-open');yield SimpleNamespace();events.append('receiver-closed')
            def natural(case,ctl,exe,plan,**kw):
                kw['before_play']();events.append('selected');(case/'dump').mkdir();target=case/'target-00';target.mkdir();(target/'program.fill').write_bytes(b'UNIT original raw')
                (case/'entry-receipt.json').write_text(json.dumps(dict(entryMode='natural',request=kw['entry_request'],response=dict(dispatched={'seq':7},result={'seq':7,'statusCode':200}))))
                return dict(dispatched={'seq':7}),[dict(directory='target-00',targetUs=1000000,nextTargetUs=None,firstPaintOffsetUs=0,decoded=dict(fixture=1,revision=1,segment=1,action=7,timeUs=1000000))]
            def compact(_):
                events.append('compact');self.assertIn('program-closed',events);return dict(verdict='PASS',verified=fault!='storage',rawRemoved=True)
            def editor(*args,**kw):events.append('capture');return 37
            def bridge(sample,*args):
                events.append('lossless');value=json.loads((sample/'sample.json').read_text());self.assertEqual(value['expected']['action'],7);self.assertEqual(value['expectedEditorAction'],37)
                return dict(verdict='FAIL' if fault=='lossless' else 'PASS')
            def compare(*args):events.append('four-plane');return {'verdict':'PASS'}
            with patch.object(adapter,'engine',engine),patch.object(adapter,'natural_samples',side_effect=natural),patch.object(adapter,'editor_capture',side_effect=editor),patch.object(adapter,'bridge',side_effect=bridge),patch.object(adapter,'quiet'),patch.object(series,'compact_dump',side_effect=compact),patch.object(series,'check_disk'),patch('ndi_front.owned_transport',transport),patch('ndi_matrix.wait_candidates',side_effect=lambda *args:events.append('ndi-candidates')),patch('ndi_matrix.compare',side_effect=compare):
                if fault:
                    with self.assertRaises(ValueError):series.run_cases(auth,root/'seed',root/'hook',root/'pair',out,prepared,ndi_executable=root/'ndi',judge_executable=root/'judge')
                else:
                    result=series.run_cases(auth,root/'seed',root/'hook',root/'pair',out,prepared,ndi_executable=root/'ndi',judge_executable=root/'judge')
                    self.assertEqual(len(result),1);self.assertEqual(result[0]['status'],'PASS')
            if fault=='storage':self.assertNotIn('editor-open',events)
            if fault=='lossless':self.assertNotIn('four-plane',events)
            if fault:
                stop=json.loads((out/'stop.json').read_text());self.assertFalse(stop['resampled']);self.assertTrue(stop['retained'])
            if not fault:
                self.assertLess(events.index('receiver-closed'),events.index('program-closed'))
                self.assertLess(events.index('program-closed'),events.index('compact'));self.assertLess(events.index('compact'),events.index('editor-open'))
                self.assertLess(events.index('lossless'),events.index('four-plane'))
                sample=out/'F1/in/program/target-00';self.assertEqual((sample/'program.fill').read_bytes(),b'UNIT original raw')
                self.assertEqual(json.loads((out/'F1/in/reference-source/setup-binding-receipt.json').read_text())['verdict'],'PASS')
    def test_first_sample_and_actual_setup_are_retained_in_split_lifetimes(self):self.exercise()
    def test_lossless_failure_never_runs_ndi_judge_or_replaces_sample(self):self.exercise('lossless')
    def test_unverified_compaction_stops_before_any_editor_reference(self):self.exercise('storage')
    def test_exact_candidates_refuse_missing_key_and_do_not_substitute_later_identity(self):
        from ndi_matrix import wait_candidates
        selected=[dict(decoded=dict(fixture=1,revision=1,action=7,segment=1,timeUs=1000000))]
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp);child=SimpleNamespace(poll=lambda:1)
            with self.assertRaisesRegex(ValueError,'first exact identity/time KEY'):wait_candidates(child,root,selected)
            path=root/'candidates-ready.json';path.write_text(json.dumps(dict(verdict='CAPTURED_NOT_JUDGED',selected=[dict(selected[0]['decoded'],timeUs=1000001)])))
            with self.assertRaisesRegex(ValueError,'original selected program identities'):wait_candidates(child,root,selected)
            path.write_text(json.dumps(dict(verdict='CAPTURED_NOT_JUDGED',selected=[selected[0]['decoded']])))
            wait_candidates(child,root,selected)
            with self.assertRaisesRegex(ValueError,'empty program selection'):wait_candidates(child,root,[])
    def test_front_waits_for_exact_first_key_before_closing_the_same_f1_proof(self):
        import ndi_front,ndi_matrix
        events=[];ready=False
        class UnitBoundary(RuntimeError):pass
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp);cert=self.fixture(root)
            @contextmanager
            def engine(*args,**kw):
                def ctl(*args):
                    if args[0]=='import':return dict(manifestUrl='/library/'+'a'*64+'/manifest.ograf.json',contentHash='a'*64)
                    return dict(result={'statusCode':200})
                try:yield None,ctl
                finally:events.append('engine-closed')
            @contextmanager
            def transport(exe,out,mode,**kw):
                out.mkdir();events.append(kw)
                try:yield SimpleNamespace(poll=lambda:None)
                finally:
                    if not ready:raise UnitBoundary('UNIT stopped before first KEY')
                    events.append('receiver-closed')
            def natural(case,*args,**kw):
                kw['before_play']();(case/'dump').mkdir()
                samples=[dict(directory='target-00',decoded=dict(fixture=1,revision=1,action=7,segment=1,timeUs=1000000))]
                (case/'selection.json').write_text(json.dumps(samples));return {},samples
            def candidates(child,out,samples):
                nonlocal ready
                options=events[-1];self.assertEqual(options['targets'],[1000000]);self.assertEqual(options['durationUs'],1000000)
                self.assertEqual(json.loads(Path(options['programSelection']).read_text()),samples)
                (out/'candidates-ready.json').write_text(json.dumps(dict(verdict='CAPTURED_NOT_JUDGED',selected=[s['decoded'] for s in samples])))
                actual_wait(child,out,samples);ready=True
            def compact(path):
                if ready:
                    self.assertEqual(events[-2:],['receiver-closed','engine-closed'])
                    raise UnitBoundary('UNIT reached compaction after exact KEY closure')
                return dict(verdict='PASS',verified=True,rawRemoved=True)
            actual_wait=ndi_matrix.wait_candidates
            with patch.object(adapter,'engine',engine),patch.object(adapter,'natural_samples',side_effect=natural),patch.object(adapter,'quiet'),patch.object(ndi_front,'check_disk'),patch.object(ndi_front,'owned_transport',transport),patch.object(ndi_front,'compact_dump',side_effect=compact),patch.object(ndi_matrix,'wait_candidates',side_effect=candidates):
                out=root/'front';out.mkdir()
                with self.assertRaisesRegex(UnitBoundary,'after exact KEY closure'):
                    ndi_front.positive(root,out,root/'auth',root/'seed',root/'hook',root/'pair',root/'ndi')

if __name__=='__main__':unittest.main()

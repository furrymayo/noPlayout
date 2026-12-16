"""Front-lane logic/unit controls only. Fake reports do not qualify live NDI."""
import hashlib,importlib,json,tempfile,unittest,zipfile
from pathlib import Path
from unittest.mock import patch

class FrontLaneTests(unittest.TestCase):
    def test_ndi_launcher_is_first_in_the_declared_operator_order(self):
        kit=importlib.import_module('kit')
        self.assertEqual(kit.DOUBLE_CLICK_ORDER[0],'RUN-M5-NDI.command')
    def test_runtime_absence_is_studio_only_exception_and_never_a_positive(self):
        m=importlib.import_module('ndi_front');probe=dict(verdict='NDI_RUNTIME_ABSENT',searched=['unit path'])
        for studio,status in [(True,'NDI_RUNTIME_ABSENT_STUDIO'),(False,'STOP')]:
            rows=m.front_rows(probe,studio)
            self.assertEqual(set(rows),{'runtime','fourPlanePositive','oraclePassed'})
            self.assertTrue(all(r['status']==status and not r['qualification'] for r in rows.values()))
    def test_missing_runtime_never_starts_a_capture(self):
        m=importlib.import_module('ndi_front')
        with tempfile.TemporaryDirectory() as tmp,patch.object(m,'runtime_probe',return_value=dict(verdict='NDI_RUNTIME_ABSENT',searched=['unit path'])),patch.object(m,'positive') as positive:
            root=Path(tmp);out=root/'front';rows=m.run_front(root,out,root,root,root,root,root,studio=True)
            self.assertEqual(rows['fourPlanePositive']['status'],'NDI_RUNTIME_ABSENT_STUDIO');positive.assert_not_called()
    def test_installed_kit_profile_paths_do_not_use_machine_default_temporary_directory(self):
        m=importlib.import_module('receiver_adapter');installed=Path('/Users')/'Shared'/'noplayout-kit-m5'
        with patch.object(m,'ROOT',installed):
            self.assertEqual(m.profile_path('F1').parent,installed/'work/profiles')
    def test_existing_receiver_gate_consumes_real_judge_verdict_and_refuses_failed_judge(self):
        m=importlib.import_module('ndi_front')
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            for verdict,expected in [('PASS',True),('FAIL',False)]:
                out=root/verdict;out.mkdir();report=dict(verdict=verdict,lossless={'identityMatches':True},ndi={'ndiVerdict':'PASS'})
                actual=m.consume_oracle(root,out,'NOPLAYOUT M5 unit',report)
                self.assertEqual(actual['oraclePassed'],expected)
                self.assertIn('not continuous',actual['scope'])
    def test_seed_curator_copies_only_exact_saved_record_and_refuses_wrong_revision(self):
        m=importlib.import_module('ndi_front')
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp);authored=root/'authored';case=authored/'F1';case.mkdir(parents=True)
            document={'id':'unit'};archive=case/'export.zip'
            with zipfile.ZipFile(archive,'x') as zipped:zipped.writestr('noplayout.designed.json',json.dumps(document))
            certificate=dict(documentId='unit',revision=1,exportSha256=hashlib.sha256(archive.read_bytes()).hexdigest());(case/'receipt.json').write_text(json.dumps(certificate))
            key=hashlib.sha256(b'unit').hexdigest();seed=root/'source';folder=seed/key;folder.mkdir(parents=True)
            record:dict=dict(formatVersion=1,deleted=False,resource=dict(id='unit',revision=1,document=document),publication=dict(documentId='unit',documentRevision=1,packageHash='a'*64));raw=json.dumps(record).encode();(folder/'document.json').write_bytes(raw)
            (folder/'document.last-good.json').write_text('unit backup must not copy')
            out=root/'curated';receipts=m.curate_seed(authored,seed,out,['F1'])
            self.assertEqual((out/key/'document.json').read_bytes(),raw);self.assertEqual(len(list(out.rglob('*'))),2)
            self.assertEqual(receipts[0]['recordSha256'],hashlib.sha256(raw).hexdigest())
            record['resource']['revision']=2;(folder/'document.json').write_text(json.dumps(record))
            with self.assertRaisesRegex(ValueError,'exact certified'):m.curate_seed(authored,seed,root/'wrong',['F1'])

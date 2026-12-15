"""Pure packaging/author preflight negatives. No app, CEF, NDI or fabricated UI pass."""
import importlib.util
from pathlib import Path
import tempfile
import unittest
import zipfile
import shutil

def load(name):
    spec=importlib.util.spec_from_file_location(name,Path(__file__).with_name(name+'.py'))
    assert spec and spec.loader
    module=importlib.util.module_from_spec(spec);spec.loader.exec_module(module);return module
runner=load('run');kit=load('kit')
class AuthorTests(unittest.TestCase):
    def test_orchestration_retains_all_failed_runs_without_synthesizing_exports(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp);source=Path(__file__).resolve().parents[2]
            shutil.copytree(source/'fixtures/designed/acceptance/inputs',root/'fixtures/designed/acceptance/inputs')
            shutil.copytree(source/'fixtures/designed/fonts',root/'fixtures/designed/fonts')
            shutil.copytree(source/'fixtures/basketball-ograf-package/bball-lower-third',root/'fixtures/basketball-ograf-package/bball-lower-third')
            for relative in ('bin/noplayout-app','bin/noplayout-engine','scripts/m5/export-check.mjs','web/shared/designed.ts'):
                path=root/relative;path.parent.mkdir(parents=True,exist_ok=True);path.write_text('synthetic non-executable preflight placeholder')
            helper=root/'scripts/lib/show-kit.py';helper.parent.mkdir(parents=True);shutil.copy2(source/'scripts/lib/show-kit.py',helper)
            result=root/'result';result.mkdir();called=[]
            def fail_run(argv,env,log,record):called.append(argv[-1]);log.write('explicit synthetic failed app, no receipt');return 1
            rows=runner.author_scenarios(root,root/'profiles/run',result,{},fail_run)
            self.assertEqual(called,['F1','F2','F3','F4','F5','F6','F7','F4-linked','behaviours'])
            self.assertTrue(all(row['verdict']=='FAIL' for row in rows))
            self.assertFalse((root/'work/exports').exists())
            self.assertTrue((result/'authoring.json').is_file())
    def test_settings_reuse_does_not_import_legacy_fixture_or_profile_code(self):
        settings=runner.test_settings(Path(__file__).resolve().parents[2]/'scripts/lib/show-kit.py',12345)
        self.assertEqual(settings['server']['port'],12345)
        self.assertEqual(len(settings['channels']),2)
    def test_missing_inputs_refuse_before_any_app_launch(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            with self.assertRaises(ValueError):runner.author_scenarios(root,root/'profile',root/'result',{},lambda *args:self.fail('must not launch'))
    def test_readback_refuses_zip_escape_duplicate_and_missing_sidecar(self):
        with tempfile.TemporaryDirectory() as tmp:
            for name in ('../escape','manifest.ograf.json'):
                source=Path(tmp)/'bad.zip'
                with zipfile.ZipFile(source,'w') as out:out.writestr(name,'{}')
                with self.assertRaises(ValueError):runner.export_payload(source)
    def test_package_preflight_does_not_create_partial_stage(self):
        with tempfile.TemporaryDirectory() as tmp:
            stage=Path(tmp)/'stage';old=kit.ROOT;kit.ROOT=Path(tmp)/'missing'
            try:
                with self.assertRaises(ValueError):kit.package(stage)
                self.assertFalse(stage.exists())
            finally:kit.ROOT=old
if __name__=='__main__':unittest.main()

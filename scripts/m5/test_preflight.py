"""Source inventory negatives only; placeholders are not built executables or UI evidence."""
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
spec=importlib.util.spec_from_file_location('kit_preflight',Path(__file__).with_name('kit.py'))
assert spec and spec.loader
kit=importlib.util.module_from_spec(spec);spec.loader.exec_module(kit)
class SourcePreflightTests(unittest.TestCase):
    def test_absent_products_and_manifest_fail_without_creating_a_stage(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            report=kit.source_readiness(root)
            self.assertEqual(report['verdict'],'FAIL')
            self.assertIn('target/release/noplayout-engine',report['missingBuildProducts'])
            self.assertIn('scenario manifest missing',report['integrationBlocks'])
            self.assertEqual(list(root.iterdir()),[])
    def test_built_placeholders_do_not_hide_named_preview_integration_block(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            for name in kit.BUILD_PRODUCTS:
                path=root/name;path.parent.mkdir(parents=True,exist_ok=True);path.write_bytes(b'synthetic non-executable inventory placeholder')
            manifest=root/'fixtures/designed/acceptance/scenarios.json';manifest.parent.mkdir(parents=True)
            reason='editor preview browser/frame/lossless capture not integrated (E, ADR 0156)'
            manifest.write_text(json.dumps(dict(ready=False,pending=[reason])))
            report=kit.source_readiness(root)
            self.assertEqual(report['missingBuildProducts'],[])
            self.assertEqual(report['verdict'],'FAIL')
            self.assertIn(reason,report['integrationBlocks'])
            self.assertFalse((root/'target/kit').exists())
    def test_dry_run_reports_source_and_runtime_blocks_when_stage_is_empty(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp);stage=root/'target/kit/absent'
            report=kit.dry_run(root,stage,lambda _:dict(verdict='FAIL',reason='runtime negative control'))
            self.assertEqual(report['verdict'],'FAIL')
            self.assertEqual(report['runtime']['reason'],'runtime negative control')
            self.assertEqual(report['sourceReadiness']['verdict'],'FAIL')
            self.assertTrue(report['missing'])
            self.assertFalse(stage.exists())
if __name__=='__main__':unittest.main()

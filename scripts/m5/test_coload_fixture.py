"""Byte-identical ordinary oracle workload/inventory UNIT controls; not Designed or physical proof."""
import hashlib,json,tempfile,unittest
from pathlib import Path
from unittest.mock import patch
import kit

class CoLoadFixtureTests(unittest.TestCase):
    def test_packaged_workload_is_complete_and_byte_identical(self):
        with tempfile.TemporaryDirectory() as tmp:
            target=Path(tmp).resolve();kit.copy_coload_fixture(kit.ROOT,target)
            self.assertEqual(set(p.name for p in (kit.ROOT/'fixtures/frame-oracle').iterdir()),{Path(n).name for n in kit.COLOAD_FIXTURE_FILES})
            for name in kit.COLOAD_FIXTURE_FILES:
                self.assertIn(name,kit.REQUIRED)
                original=(kit.ROOT/name).read_bytes();copied=(target/name).read_bytes()
                self.assertEqual(copied,original)
                self.assertEqual(hashlib.sha256(copied).hexdigest(),hashlib.sha256(original).hexdigest())
            manifest=json.loads((target/'fixtures/frame-oracle/frame-oracle.ograf.json').read_text())
            self.assertEqual(manifest['main'],'graphic.mjs')
            self.assertTrue((target/'fixtures/frame-oracle'/manifest['main']).is_file())
            module=(target/'fixtures/frame-oracle/graphic.mjs').read_text()
            self.assertNotIn('fetch(',module);self.assertNotIn('import ',module)
    def test_missing_source_refuses_before_copying_any_asset(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp).resolve();source=root/'source';source.mkdir();target=root/'target'
            for name in kit.COLOAD_FIXTURE_FILES:
                path=source/name;path.parent.mkdir(parents=True,exist_ok=True);path.write_bytes((kit.ROOT/name).read_bytes())
            (source/kit.COLOAD_FIXTURE_FILES[-1]).unlink()
            with self.assertRaises(ValueError):kit.copy_coload_fixture(source,target)
            self.assertFalse(target.exists())
    def test_inventory_refuses_missing_or_tampered_workload_without_ready_bypass(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp).resolve()
            for name in kit.REQUIRED:
                path=root/name;path.parent.mkdir(parents=True,exist_ok=True);path.write_bytes(b'UNIT inventory placeholder, not a kit')
            for name in kit.COLOAD_FIXTURE_FILES:(root/name).unlink()
            kit.copy_coload_fixture(kit.ROOT,root)
            (root/'VERSION').write_text('a'*40);(root/'fixtures/designed/acceptance/scenarios.json').write_text('{"ready":false}')
            kit.write_inventory(root)
            self.assertEqual(kit.inspect(root,require_ready=False)['verdict'],'PASS')
            self.assertEqual(kit.inspect(root,require_ready=True)['verdict'],'FAIL')
            for name in kit.COLOAD_FIXTURE_FILES:
                path=root/name;original=path.read_bytes();path.write_bytes(b'UNIT tampered')
                self.assertEqual(kit.inspect(root,require_ready=False)['verdict'],'FAIL')
                path.unlink();self.assertIn(name,kit.inspect(root,require_ready=False)['missing'])
                path.write_bytes(original)

if __name__=='__main__':unittest.main()

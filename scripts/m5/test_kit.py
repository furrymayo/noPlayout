"""Synthetic path/inventory controls; no real kit or NDI claim."""
import importlib.util
from pathlib import Path
import tempfile
import unittest
spec=importlib.util.spec_from_file_location('m5kit',Path(__file__).with_name('kit.py'))
assert spec and spec.loader
m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
class KitTests(unittest.TestCase):
    def test_install_destination_and_all_launchers_remain_in_m5(self):
        self.assertEqual(str(m.INSTALL),'/Users/Shared/noplayout-kit-m5')
        for name in m.LAUNCHERS:
            text=(m.ROOT/'scripts/kit'/name).read_text()
            self.assertIn('scripts/m5/kit.py',text)
            self.assertNotIn('Application Support',text)
            self.assertNotIn('noplayout-kit-m4',text)
        with self.assertRaises(ValueError):m.inside(m.INSTALL,Path('/Users/Shared/noplayout-kit-m4'))
    def test_symlink_and_parent_escape_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            base=Path(tmp)/'root';base.mkdir();other=Path(tmp)/'outside';other.mkdir()
            (base/'link').symlink_to(other,target_is_directory=True)
            for path in [base/'../outside',base/'link/file']:
                with self.assertRaises(ValueError):m.inside(base,path)
    def test_inventory_rejects_secret_profile_and_absolute_entries(self):
        for name in ['.env','token','profile/settings.json','/etc/passwd','../escape']:
            with self.assertRaises(ValueError):m.safe_entry(name)
        self.assertEqual(m.safe_entry('bin/host/ograf-host.js'),'bin/host/ograf-host.js')
    def test_missing_dependency_is_not_kit_ready(self):
        with tempfile.TemporaryDirectory() as tmp:
            result=m.inspect(Path(tmp))
            self.assertEqual(result['verdict'],'FAIL')
            self.assertTrue(result['missing'])
if __name__=='__main__':unittest.main()

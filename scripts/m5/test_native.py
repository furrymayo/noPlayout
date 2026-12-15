"""Native-transfer evidence controls. Synthetic unit vectors are never M2 evidence."""
import importlib.util
from pathlib import Path
import tempfile
import unittest
spec=importlib.util.spec_from_file_location('native_checks',Path(__file__).with_name('native.py'))
assert spec and spec.loader
m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
class NativeTests(unittest.TestCase):
    def test_a_short_crossing_cannot_stand_in_for_an_observed_open_sheet(self):
        rows=[dict(kind='sample',atMs=t,apiRttMs=10,paints=t,takeSeq=t//1000+1) for t in range(0,2100,100)]
        self.assertEqual(m.judge_interval(rows,950,1050,1000)['verdict'],'FAIL')

    def test_file_audit_retains_both_outputs_and_rejects_changed_original(self):
        import zipfile
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp);records=[];audit=m.Audit(root,records.append)
            def step(op,writing=False,exists=False):return audit.check(dict(requestId=1,op=op,writingSeen=writing,namedExists=exists))
            self.assertTrue(step('before'));self.assertTrue(step('cancel'))
            folder=root/m.BASENAME;folder.mkdir();(folder/'synthetic.ograf.json').write_text('{}')
            self.assertTrue(step('folder',True))
            with zipfile.ZipFile(root/(m.BASENAME+'.zip'),'w') as out:out.writestr('synthetic.ograf.json','{}')
            self.assertTrue(step('zip',True))
            (folder/'synthetic.ograf.json').write_text('changed')
            with self.assertRaises(ValueError):step('exists',True,True)
            (folder/'synthetic.ograf.json').write_text('{}')
            self.assertTrue(step('exists',True,True));self.assertTrue(step('reveal'))
            self.assertEqual([r['step'] for r in records],list(m.STEPS))
            with self.assertRaises(ValueError):step('exists',True,True)

    def test_cancel_and_repeat_require_byte_identical_tree_and_no_hidden_residue(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp);before=m.snapshot(root)
            self.assertEqual(before,m.snapshot(root))
            (root/'original').write_bytes(b'original')
            after=m.snapshot(root);self.assertNotEqual(before,after)
            (root/'original').write_bytes(b'changed');self.assertNotEqual(after,m.snapshot(root))
            (root/'.native-stage').mkdir()
            with self.assertRaises(ValueError):m.snapshot(root)
    def test_nohang_covers_edges_and_fails_missing_frozen_or_late_observations(self):
        rows=[dict(kind='sample',atMs=t,apiRttMs=10,paints=t,takeSeq=t//1000+1) for t in range(0,5100,100)]
        self.assertEqual(m.judge_interval(rows,0,5000,1000)['verdict'],'PASS')
        for bad in ([],[dict(r,paints=1) for r in rows],[r for r in rows if not 1000<r['atMs']<3000],[dict(r,apiRttMs=1001) for r in rows]):
            self.assertEqual(m.judge_interval(bad,0,5000,1000)['verdict'],'FAIL')
    def test_destination_must_be_new_and_contained_without_symlinks(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp);dest=m.destination(root,'run1');self.assertTrue(dest.is_dir())
            with self.assertRaises(ValueError):m.destination(root,'../escape')
            with self.assertRaises(ValueError):m.destination(root,'run1')
if __name__=='__main__':unittest.main()

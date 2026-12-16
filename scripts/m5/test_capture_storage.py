"""Storage unit controls; generated data is never native/pixel qualification."""
import importlib,json,tempfile,unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock,patch
import io

class CaptureStorageTests(unittest.TestCase):
    def module(self):return importlib.import_module('capture_storage')
    def test_series60_and_step20_bounds_are_inclusive(self):
        m=self.module()
        with tempfile.TemporaryDirectory() as tmp:
            for minimum in (m.SERIES_MIN_FREE,m.STEP_MIN_FREE):
                with patch.object(m.shutil,'disk_usage',return_value=SimpleNamespace(free=minimum)):
                    self.assertEqual(m.check_disk(Path(tmp),minimum)['availableBytes'],minimum)
                with patch.object(m.shutil,'disk_usage',return_value=SimpleNamespace(free=minimum-1)):
                    with self.assertRaisesRegex(m.DiskStop,'INFRA_STOP_DISK'):m.check_disk(Path(tmp),minimum)
    def test_atomic_receipt_failure_preserves_old_and_leaves_no_partial_final(self):
        m=self.module()
        with tempfile.TemporaryDirectory() as tmp:
            p=Path(tmp)/'receipt.json';m.atomic_json(p,{'original':True})
            def fail(value,stream,**kwargs):stream.write('{partial');raise OSError(28,'unit ENOSPC')
            with patch.object(m.json,'dump',side_effect=fail),self.assertRaises(OSError):m.atomic_json(p,{'new':True})
            self.assertEqual(json.loads(p.read_text()),{'original':True});self.assertEqual([q.name for q in p.parent.iterdir()],['receipt.json'])
    def test_real_tar_zstd_compaction_verifies_before_removing_raw(self):
        m=self.module()
        with tempfile.TemporaryDirectory() as tmp:
            d=Path(tmp)/'dump';(d/'fill').mkdir(parents=True);(d/'fill/frame.raw').write_bytes(b'unit pixels'*1000);(d/'index.jsonl').write_bytes(b'{"unit":true}\n')
            result=m.compact_dump(d)
            self.assertEqual(result['verdict'],'PASS');self.assertFalse(d.exists());self.assertTrue(d.with_suffix('.tar.zst').is_file());self.assertTrue(d.with_suffix('.sha256').is_file())
            self.assertEqual(m.verify_archive(d.with_suffix('.tar.zst'),result['manifest']),result['manifest'])
    def test_failed_verification_never_removes_original(self):
        m=self.module()
        with tempfile.TemporaryDirectory() as tmp:
            d=Path(tmp)/'dump';d.mkdir();(d/'raw').write_bytes(b'original')
            with patch.object(m,'verify_archive',side_effect=ValueError('unit corrupt archive')),self.assertRaises(ValueError):m.compact_dump(d)
            self.assertEqual((d/'raw').read_bytes(),b'original')
    def test_symlinks_are_not_followed_or_compacted(self):
        m=self.module()
        with tempfile.TemporaryDirectory() as tmp:
            d=Path(tmp)/'dump';d.mkdir();outside=Path(tmp)/'outside';outside.write_bytes(b'unit');(d/'link').symlink_to(outside)
            with self.assertRaises(ValueError):m.compact_dump(d)
            self.assertTrue(d.exists());self.assertEqual(outside.read_bytes(),b'unit')
    def test_compressor_spawn_failure_reaps_owned_tar_and_retains_raw(self):
        m=self.module();child=SimpleNamespace(stdout=io.BytesIO(),wait=Mock(return_value=0))
        with tempfile.TemporaryDirectory() as tmp:
            d=Path(tmp)/'dump';d.mkdir();(d/'raw').write_bytes(b'original')
            with patch.object(m.subprocess,'Popen',return_value=child),patch.object(m.subprocess,'run',side_effect=FileNotFoundError('unit compressor absent')):
                with self.assertRaises(FileNotFoundError):m.compact_dump(d)
            child.wait.assert_called_once();self.assertEqual((d/'raw').read_bytes(),b'original')

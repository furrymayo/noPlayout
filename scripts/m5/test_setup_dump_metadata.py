"""Canonical setup metadata classifier: generated initialization only, never capture evidence."""
import hashlib,json,os,tempfile,unittest
from pathlib import Path
from typing import Any
from unittest.mock import patch
from setup_dump_metadata import classify_dump

# Generated values with the actual 88-byte initialization schema, not a live epoch.
EPOCH=b'{"monoNs":123456789012345,"utc100ns":123456789012345678,"rateNum":60000,"rateDen":1001}\n'

def initialized(root):
    for base in (root/'dump',root/'dump/g1'):
        base.mkdir(parents=True)
        (base/'epoch.json').write_bytes(EPOCH)
        for plane in ('fill','key'):
            (base/plane).mkdir();(base/(plane+'.jsonl')).write_bytes(b'')

@unittest.skipUnless(os.name=='posix','canonical classifier uses POSIX no-follow directory descriptors')
class SetupDumpMetadataTests(unittest.TestCase):
    def test_verified_initialization_is_176_metadata_bytes_not_raw_capture(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp).resolve();initialized(root);value:Any=classify_dump(root)
            self.assertEqual(len(EPOCH),88)
            self.assertEqual((value['totalBytes'],value['metadataBytes']),(176,176))
            self.assertEqual(value['emptyIndexFiles'],4)
            self.assertEqual((value['rawFrameFiles'],value['rawFrameBytes']),(0,0))
            self.assertTrue(value['triggerAbsent']);self.assertFalse(value['qualification'])
            self.assertEqual(len(value['files']),6)
            for row in value['files']:
                data=(root/row['path']).read_bytes()
                self.assertEqual(row['bytes'],len(data));self.assertEqual(row['sha256'],hashlib.sha256(data).hexdigest())
    def test_absent_reference_and_empty_dump(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp).resolve()
            for present in (False,True):
                if present:(root/'dump').mkdir()
                value=classify_dump(root)
                self.assertEqual(value['totalBytes'],0);self.assertEqual(value['files'],[])
                self.assertEqual(value['dumpPresent'],present)
    def test_raw_index_trigger_unknown_and_bad_generation_refuse(self):
        files=[('dump/fill/00000000.raw',b'x'),('dump/g1/key/00000000.raw',b''),
               ('dump/zero.raw',b''),('dump/fill.jsonl',b'{"k":0}\n'),('dump/g1/key.jsonl',b'\n'),
               ('capture-start',b''),('dump/unknown',b''),('dump/g1/unknown',b'x')]
        directories=['dump/unknown-dir','dump/g0','dump/g01','dump/g-1','dump/g+1','dump/g1.0',
                     'dump/g 1','dump/g1 ','dump/g١','dump/g1/g2','dump/g1/fill/nested',
                     'dump/g1/key/extra','dump/g1\\..\\g2','dump/g4294967296']
        for relative,data in files+[(name,None) for name in directories]:
            with self.subTest(entry=relative),tempfile.TemporaryDirectory() as tmp:
                root=Path(tmp).resolve();initialized(root);path=root/relative
                if data is None:path.mkdir(parents=True)
                else:path.write_bytes(data)
                with self.assertRaises(ValueError):classify_dump(root)
    def test_epoch_invalid_types_keys_rate_and_bounded_read(self):
        good=json.loads(EPOCH)
        cases=[b'[]',b'null',b'1',b'false',b'"text"',b'{}',b'invalid',b'\xff',b' '*1025,
               EPOCH.replace(b'"monoNs":',b'"monoNs":1,"monoNs":')]
        for key in good:
            for bad in (True,False,None,1.0,'1',[],{}):cases.append(json.dumps(dict(good,**{key:bad})).encode())
            cases.append(json.dumps({k:v for k,v in good.items() if k!=key}).encode())
        cases.extend(json.dumps(value).encode() for value in (dict(good,extra=1),dict(good,rateNum=30000),dict(good,rateDen=1000)))
        for data in cases:
            with self.subTest(data=data[:100]),tempfile.TemporaryDirectory() as tmp:
                root=Path(tmp).resolve();initialized(root);(root/'dump/epoch.json').write_bytes(data)
                with self.assertRaises(ValueError):classify_dump(root)
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp).resolve();initialized(root);sizes=[];original=os.read
            def read(fd,size):sizes.append(size);return original(fd,size)
            with patch('setup_dump_metadata.os.read',side_effect=read):classify_dump(root)
            self.assertTrue(sizes);self.assertLessEqual(max(sizes),1025)
    def test_symlinks_broken_trigger_and_nonregular_entries_refuse(self):
        for relative in ('capture-start','dump','dump/epoch.json','dump/key.jsonl','dump/g1','dump/g1/fill','dump/fill/00000000.raw'):
            with self.subTest(entry=relative),tempfile.TemporaryDirectory() as tmp:
                root=Path(tmp).resolve();initialized(root);path=root/relative
                if path.is_dir():path.rename(root/'displaced')
                elif path.exists():path.unlink()
                path.symlink_to(root/'missing')
                with self.assertRaises(ValueError):classify_dump(root)
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp).resolve();initialized(root);(root/'dump/epoch.json').unlink();os.mkfifo(root/'dump/epoch.json')
            with self.assertRaises(ValueError):classify_dump(root)
    def test_noncanonical_source_and_parent_symlink_refuse(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp).resolve();initialized(root);(root/'link').symlink_to(root,target_is_directory=True)
            for spelling in (str(root)+'/./',str(root)+'/../'+root.name,str(root)+'//',root/'link'):
                with self.subTest(spelling=str(spelling)),self.assertRaises(ValueError):classify_dump(spelling)

if __name__=='__main__':unittest.main()

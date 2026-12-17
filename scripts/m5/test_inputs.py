"""Generic generated input assets, never renderer captures."""
from pathlib import Path
import struct
import unittest
import zlib
class InputsTests(unittest.TestCase):
    def test_generic_images_are_distinct_pngs_with_valid_chunks(self):
        root=Path(__file__).resolve().parents[2]/'fixtures/designed/acceptance/inputs'
        images=[]
        for name in ('image-a.png','image-b.png'):
            b=(root/name).read_bytes();images.append(b);self.assertEqual(b[:8],b'\x89PNG\r\n\x1a\n');at=8
            while at<len(b):
                size=struct.unpack_from('>I',b,at)[0];chunk=b[at+4:at+8+size]
                self.assertEqual(zlib.crc32(chunk)&0xffffffff,struct.unpack_from('>I',b,at+8+size)[0]);at+=12+size
            self.assertEqual(at,len(b))
        self.assertNotEqual(*images)
if __name__=='__main__':unittest.main()

import importlib.util
import io
from pathlib import Path
import unittest
import zipfile
spec=importlib.util.spec_from_file_location('ograf_recipe',Path(__file__).with_name('prepare.py'));assert spec and spec.loader
m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
class RecipeTests(unittest.TestCase):
    def archive(self,names):
        stream=io.BytesIO()
        with zipfile.ZipFile(stream,'w') as z:
            for name in names:z.writestr(name,'{}')
        stream.seek(0);return stream
    def test_manifest_suffix_and_no_traversal(self):
        for names in [['manifest.json'],['../graphic.ograf.json'],['graphic.ograf.json','/escape']]:
            with self.assertRaises(ValueError):m.validate_export(self.archive(names))
        self.assertEqual(m.validate_export(self.archive(['f7.ograf.json','graphic.mjs'])),['f7.ograf.json','graphic.mjs'])
    def test_executed_robin_digest_not_stale_plan_digest(self):
        text=Path(__file__).with_name('Dockerfile').read_text()
        self.assertEqual(text.count(m.BASE),2)
        self.assertEqual(m.COMMIT,'7a5bc8876d434df1cc3d05624c865aa8dfab39d2')
if __name__=='__main__':unittest.main()

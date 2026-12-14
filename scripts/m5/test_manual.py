"""Manual picker protocol only; never starts an app or System Events."""
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
spec=importlib.util.spec_from_file_location('m5run',Path(__file__).with_name('run.py'))
assert spec and spec.loader
m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
class ManualPickerTests(unittest.TestCase):
    def test_manual_choice_and_cancel_are_explicit_and_retained(self):
        for answer,confirmed in [('',True),('cancel',False)]:
            with tempfile.TemporaryDirectory() as tmp:
                root=Path(tmp);inputs=root/'inputs';inputs.mkdir();(inputs/'image-a.png').write_bytes(b'synthetic input')
                request=root/'manual-request-1.json';request.write_text(json.dumps(dict(requestId=1,asset='image-a',filename='image-a.png')))
                records=[];prompts=[]
                def prompt(text):prompts.append(text);return answer
                m.respond_manual(request,inputs,records.append,prompt)
                reply=json.loads((root/'manual-response-1.json').read_text())
                self.assertEqual(reply,dict(requestId=1,confirmed=confirmed))
                self.assertEqual(records[0]['path'],'manual');self.assertEqual(records[0]['confirmed'],confirmed)
                self.assertIn('noPlayout',prompts[0]);self.assertIn('cancel',prompts[0])
    def test_unknown_asset_and_escape_are_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp);request=root/'manual-request-1.json'
            request.write_text(json.dumps(dict(requestId=1,asset='image-a',filename='../outside')))
            with self.assertRaises(ValueError):m.respond_manual(request,root,lambda _:None,lambda _: '')

if __name__=='__main__':unittest.main()

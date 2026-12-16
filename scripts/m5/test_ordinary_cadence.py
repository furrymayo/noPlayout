"""Ordinary cadence lifecycle unit controls use ONLY explicit mocked unit inputs."""
from contextlib import contextmanager
import importlib
import json
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

class OrdinaryCadenceTests(unittest.TestCase):
    def test_partial_index_publication_is_waited_out_and_owned_cleanup_is_checked(self):
        m=importlib.import_module('ordinary_cadence')
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp);source=root/'authored/F6';source.mkdir(parents=True)
            (source/'receipt.json').write_text('{}');(source/'export.zip').write_bytes(b'unit archive')
            binary=root/'unit-engine';binary.write_bytes(b'unit binary')
            out=root/'run';doc=dict(segments=[dict(id=name,kind='out' if name=='out' else 'in' if name=='in' else 'step',durationMs=1000) for name in ('in','step1','step2','out')])
            rows=[dict(k=k,tc=10000000+k*1000000,width=1,height=1,bpp=4) for k in range(1,5)]
            full=''.join(json.dumps(r)+'\n' for r in rows);index=out/'dump/fill.jsonl'
            calls=[]
            class Control:
                def __call__(self,*args):return dict(manifestUrl='unit') if args[0]=='import' else dict(result=dict(statusCode=200))
                def request(self,body):
                    calls.append(body);seq=len(calls)
                    return dict(dispatched=dict(seq=seq,slot=dict(k=seq,epoch='unit')),result=dict(seq=seq,statusCode=200))
            @contextmanager
            def fake_engine(*args,**kwargs):
                self.assertIs(kwargs['identity_enabled'],False)
                (out/'dump/fill').mkdir(parents=True)
                for row in rows:(out/'dump/fill'/f"{row['k']:08}.raw").write_bytes(bytes([row['k'],0,0,255]))
                index.write_text(full[:-3]) # actual partial JSON line, not a whole indexed frame
                try:yield SimpleNamespace(request=lambda *a:dict(engine=dict(pid=77777))),Control()
                finally:index.write_text(full)
            with patch.object(m,'engine',side_effect=fake_engine),patch.object(m,'positive_document',return_value=doc),patch.object(m.subprocess,'check_output',return_value='a'*40+'\n'),patch.object(m.os,'killpg',side_effect=ProcessLookupError) as cleanup,patch.object(m.time,'sleep',side_effect=lambda _:index.write_text(full)):
                result=m.collect(binary,source.parent,root/'unit-seed',out)
            self.assertEqual(result['status'],'RECORDED')
            self.assertEqual(len(result['phases']),4);self.assertEqual(result['observedSlots'],4)
            self.assertTrue(result['ownedCleanupVerified']);cleanup.assert_called_once_with(77777,0)
            self.assertFalse(result['gate']);self.assertFalse(result['qualification'])

if __name__=='__main__':unittest.main()

"""Owned producer shutdown controls only; UNIT reports do not qualify transport."""
import json,subprocess,tempfile,time,unittest
from pathlib import Path
from types import SimpleNamespace
from typing import Any
import coload_receiver as receiver

class ProducerClose(unittest.TestCase):
    def test_forced_close_refuses_even_if_child_has_zero_status_and_clean_final(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp);p:Any=receiver.Producer.__new__(receiver.Producer)
            p.sampler=SimpleNamespace(run_id='UNIT-forced');p.phase='after';p.names={'NOPLAYOUT M5 unit'}
            p.directory=root;p.stop=root/'stop';p.failed=False;p.log=None
            value=dict(runId='UNIT-forced',phase='after',writtenUnixMs=int(time.time()*1000),sources=[dict(source='NOPLAYOUT M5 unit',rateNum=60000,rateDen=1001,report={'pass':True,'frames':600,'failures':[],'receiver':{'UNIT':True}})])
            (root/'final.json').write_text(json.dumps(value))
            calls=[]
            class Child:
                returncode=0
                def wait(self,timeout):
                    calls.append(('wait',timeout))
                    if len(calls)==1:raise subprocess.TimeoutExpired('UNIT owned child',timeout)
                    return 0
                def kill(self):calls.append(('kill',))
            p.child=Child()
            with self.assertRaisesRegex(ValueError,'session failed at close'):p.close()
            self.assertEqual(calls,[('wait',2),('kill',),('wait',2)])
            self.assertIsNone(p.child)

if __name__=='__main__':unittest.main()

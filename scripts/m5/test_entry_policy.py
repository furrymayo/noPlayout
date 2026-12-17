"""R17 glue controls: synthetic unit inputs only, never native/NDI proof."""
import importlib
import json
from pathlib import Path
import tempfile
import time
from types import SimpleNamespace
import unittest
from unittest.mock import patch

class EntryPolicyTests(unittest.TestCase):
    def adapter(self):return importlib.import_module('receiver_adapter')
    def test_entry_time_is_nonnegative_and_bound_is_independent_of_rate(self):
        m=self.adapter();p=dict(fixture=4,revision=1,action=2,segment=1,timeUs=0)
        for time_us,selected in ((-1,False),(0,True),(250000,True),(250001,False)):
            with self.subTest(timeUs=time_us):
                self.assertEqual(m.sample_eligible(dict(p,timeUs=time_us),4,1,1,0,65000000,1,1),selected)
    def test_eligibility_binds_actual_action_and_keeps_identity_components(self):
        m=self.adapter();p=dict(fixture=4,revision=1,action=2,segment=1,timeUs=36823)
        self.assertTrue(m.sample_eligible(p,4,1,1,0,65000000,60000,1001,action=2))
        for field in ('fixture','revision','action','segment'):
            with self.subTest(field=field):
                self.assertFalse(m.sample_eligible(dict(p,**{field:p[field]+1}),4,1,1,0,65000000,60000,1001,action=2))
    def test_entry_comparison_uses_decoded_time_without_mutating_declared_target(self):
        m=self.adapter();entry=dict(targetUs=0,decoded=dict(timeUs=36823))
        self.assertEqual(m.comparison_target_us(entry),36823)
        self.assertEqual(entry['targetUs'],0)
        self.assertEqual(m.comparison_target_us(dict(targetUs=10000000,decoded=dict(timeUs=9990000))),10000000)
    def test_dispatch_receipt_is_published_before_native_selector_finishes(self):
        m=self.adapter()
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp);(root/'dump').mkdir();(root/'dump/fill.jsonl').touch()
            response=dict(dispatched=dict(seq=7),result=dict(seq=7,statusCode=200))
            def complete(timeout):
                # Unit-only synchronization; NOT a product timing assertion.
                until=time.monotonic()+2
                while not (root/'sender-receipt.json').is_file() and time.monotonic()<until:time.sleep(.001)
                self.assertTrue((root/'sender-receipt.json').is_file(),'native selection needs actual dispatch binding, not an inferred action')
                self.assertEqual(json.loads((root/'sender-receipt.json').read_text())['response'],response)
                (root/'selection.json').write_text('[]')
                return ('unit-selector-tail',None)
            process=SimpleNamespace(stdout=iter(['M5_SELECTOR_READY\n']),communicate=complete,returncode=0,poll=lambda:0)
            with patch.object(m,'quiet'),patch.object(m.subprocess,'Popen',return_value=process):
                m.natural_samples(root,SimpleNamespace(request=lambda body:response),Path('unit-executable'),{})

if __name__=='__main__':unittest.main()

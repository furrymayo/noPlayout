"""Generated metadata unit vectors, not receiver measurements."""
import importlib,json,tempfile,unittest
from pathlib import Path
class ReceiverCoverageTests(unittest.TestCase):
    def test_counts_observed_slots_in_shared_inclusive_envelope(self):
        m=importlib.import_module('receiver_coverage');r=m.summarize({'fill':[{'k':8},{'k':10},{'k':12}],'key':[{'k':9},{'k':12}]})
        self.assertEqual(r['planes']['fill']['observedSlots'],3);self.assertEqual(r['planes']['key']['observedSlots'],2)
        self.assertEqual(r['planes']['fill']['expectedSlots'],5);self.assertEqual(r['planes']['key']['expectedSlots'],5)
        self.assertFalse(r['gate']);self.assertFalse(r['causeAttributed']);self.assertIsNone(r['planes']['fill']['receiverDroppedFrames'])
    def test_no_observations_not_a_zero_coverage_pass(self):
        r=importlib.import_module('receiver_coverage').summarize({'fill':[],'key':[]})
        self.assertEqual(r['status'],'NOT_YET_EXERCISED');self.assertIsNone(r['planes']['fill']['expectedSlots'])
    def test_duplicate_or_nonincreasing_slots_refused(self):
        m=importlib.import_module('receiver_coverage')
        for slots in ([1,1],[2,1]):
            with self.assertRaises(ValueError):m.summarize({'fill':[{'k':k} for k in slots],'key':[]})
    def test_records_only_complete_index_lines_without_inventing_a_drop_counter(self):
        m=importlib.import_module('receiver_coverage')
        with tempfile.TemporaryDirectory() as tmp:
            p=Path(tmp);d=p/'dump';d.mkdir();(d/'fill.jsonl').write_text('{"k":2}\n{"k":3');(d/'key.jsonl').write_text('{"k":2}\n')
            r=m.record(p);self.assertEqual(r['planes']['fill']['observedSlots'],1)
            self.assertFalse(r['gate']);self.assertEqual(json.loads((p/'receiver-coverage.json').read_text()),r)

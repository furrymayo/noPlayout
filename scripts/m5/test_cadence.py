"""Cadence diagnostics are descriptive, never picture/timing qualification gates."""
import importlib
import unittest

class CadenceTests(unittest.TestCase):
    def module(self):return importlib.import_module('cadence')
    def test_ordinary_capture_environment_never_enables_hook_flags(self):
        from pathlib import Path
        m=importlib.import_module('receiver_adapter')
        env=m.capture_environment(dict(NOPLAYOUT_M5_TEST_HOOKS='1',__NOPLAYOUT_M5_IDENTITY='1'),Path('registry.json'),Path('owned'),identity_enabled=False)
        self.assertNotIn('NOPLAYOUT_M5_TEST_HOOKS',env)
        self.assertNotIn('__NOPLAYOUT_M5_IDENTITY',env)
        self.assertNotIn('NOPLAYOUT_M5_IDENTITY_REGISTRY',env)
        self.assertEqual(env['NOPLAYOUT_DUMP_PAINTS'],str(Path('owned/dump')))
    def test_kit_cadence_row_is_caleb_pending_and_not_a_gate(self):
        row=importlib.import_module('kit').cadence_diagnostic_row()
        self.assertEqual(row['status'],'PENDING');self.assertEqual(row['owner'],'Caleb')
        self.assertFalse(row['gate']);self.assertIsNone(row['measurements'])
    def test_identity_filters_exact_tuple_and_deduplicates_repeated_slots(self):
        identity=dict(fixture=6,revision=1,action=2,segment=1)
        rows=[]
        for k,tc,paint in [(1,10000000,10),(2,10500000,10),(3,11000000,11),(4,11500000,11),(5,12500000,12)]:
            rows.append(dict(k=k,tc=tc,inc=1,paintSeq=paint,decoded=dict(identity,timeUs=0)))
        rows.insert(0,dict(k=0,tc=9000000,inc=1,paintSeq=9,decoded=dict(identity,action=1,timeUs=0)))
        result=self.module().identity_cadence(rows,identity)
        self.assertEqual(result['observedSlots'],5)
        self.assertEqual(result['distinctPaintCount'],3)
        self.assertEqual(result['distinctPaintsPerSecond'],8.0)
        self.assertEqual(result['maxInterPaintGapUs'],150000)
        self.assertFalse(result['gate']);self.assertFalse(result['causeAttributed'])
    def test_ordinary_counts_fill_hash_changes_not_repeated_output_slots(self):
        rows=[dict(k=k,tc=tc,fillSha256=digest) for k,tc,digest in [(1,10000000,'a'),(2,10500000,'a'),(3,11000000,'b'),(4,11500000,'b'),(5,12500000,'c')]]
        result=self.module().fill_cadence(rows)
        self.assertEqual(result['distinctFillCount'],3)
        self.assertEqual(result['distinctFillChangesPerSecond'],8.0)
        self.assertEqual(result['maxInterFillChangeGapUs'],150000)
        self.assertFalse(result['gate']);self.assertFalse(result['causeAttributed'])
    def test_no_observations_are_not_a_zero_cadence_pass(self):
        result=self.module().identity_cadence([],dict(fixture=6,revision=1,action=2,segment=1))
        self.assertEqual(result['status'],'NOT_YET_EXERCISED')
        self.assertIsNone(result['distinctPaintsPerSecond'])
        self.assertFalse(result['gate'])
    def test_ordinary_identical_fill_is_not_evidence_that_no_paints_happened(self):
        result=self.module().fill_cadence([dict(k=1,tc=10,fillSha256='same'),dict(k=2,tc=20,fillSha256='same')])
        self.assertEqual(result['distinctFillCount'],1)
        self.assertIsNone(result['distinctFillChangesPerSecond'])
        self.assertIn('content-change proxy',result['method'])

if __name__=='__main__':unittest.main()

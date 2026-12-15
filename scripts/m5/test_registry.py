"""Registry writer logic vectors only; real authoring is separately re-receipted."""
import copy
import hashlib
import io
import json
from pathlib import Path
import tempfile
import unittest
import zipfile
import importlib

class RegistryTests(unittest.TestCase):
    def vector(self,fixture):
        document=dict(id='authored-'+fixture,name='not-a-fixture-label',segments=[dict(id='custom-out-of-order-z'),dict(id='custom-out-of-order-a')])
        text=json.dumps(document).encode()
        manifest=dict(v_noplayout_designed=dict(documentId=document['id'],documentFile='noplayout.designed.json',documentHash=hashlib.sha256(text).hexdigest(),documentRevision=1))
        data=io.BytesIO()
        with zipfile.ZipFile(data,'w') as z:z.writestr('manifest.ograf.json',json.dumps(manifest));z.writestr('noplayout.designed.json',text)
        archive=data.getvalue()
        receipt=dict(evidence='real-edit-api',schemaValidated=True,operations=['documentCreate','previewLoad','documentSave','exportPrepare','artifactDownload','schemaReimport'],documentId=document['id'],revision=1,manifest=manifest,exportSha256=hashlib.sha256(archive).hexdigest())
        return receipt,archive
    def writer(self):return importlib.import_module('registry')
    def test_real_document_ids_and_segment_order_not_display_name_or_row_number(self):
        m=self.writer();receipt,archive=self.vector('F4-linked');entry=m.entry_from_export('F4-linked',receipt,archive)
        self.assertEqual(entry,dict(documentId='authored-F4-linked',fixture=8,segments={'custom-out-of-order-z':1,'custom-out-of-order-a':2}))
    def test_complete_registry_checks_actual_schema_and_all_eight_receipts(self):
        m=self.writer();entries=[m.entry_from_export(f,*self.vector(f)) for f in reversed(m.FIXTURE_IDS)]
        doc=m.assemble(entries);self.assertEqual(doc['format'],'m5-identity-registry/1')
        self.assertEqual({e['fixture'] for e in doc['documents']},set(range(1,9)))
        changed=copy.deepcopy(m.schema());changed['properties']['documents']['items']['properties']['fixture']['maximum']=7
        with self.assertRaisesRegex(ValueError,'schema'):m.validate(doc,changed)
    def test_duplicates_missing_and_out_of_range_are_named(self):
        m=self.writer();entries=[m.entry_from_export(f,*self.vector(f)) for f in m.FIXTURE_IDS]
        for change,reason in [('missing','missing'),('duplicate-document','duplicate'),('duplicate-fixture','duplicate'),('zero','range'),('segment-zero','range'),('duplicate-segment','duplicate')]:
            with self.subTest(change=change):
                rows=copy.deepcopy(entries)
                if change=='missing':rows.pop()
                elif change=='duplicate-document':rows[1]['documentId']=rows[0]['documentId']
                elif change=='duplicate-fixture':rows[1]['fixture']=rows[0]['fixture']
                elif change=='zero':rows[0]['fixture']=0
                elif change=='segment-zero':rows[0]['segments']['custom-out-of-order-z']=0
                else:rows[0]['segments']['custom-out-of-order-a']=1
                with self.assertRaisesRegex(ValueError,reason):m.assemble(rows)
    def test_receipt_mismatch_label_only_hash_and_u32_refused(self):
        m=self.writer()
        for field,value,reason in [('documentId','wrong','document'),('exportSha256','0'*64,'hash'),('revision',2**32,'u32'),('operations',[],'authoring')]:
            receipt,archive=self.vector('F1');receipt[field]=value
            with self.assertRaisesRegex(ValueError,reason):m.entry_from_export('F1',receipt,archive)
        for value in (-1,2**32,True,1.0):
            with self.subTest(value=value),self.assertRaisesRegex(ValueError,'action.*u32'):m.checked_action(value)
        self.assertEqual(m.checked_action(2**32-1),2**32-1)
    def test_duplicate_json_keys_and_missing_segment_ids_refused(self):
        m=self.writer()
        with self.assertRaisesRegex(ValueError,'duplicate'):m.parse(b'{"format":1,"format":2}')
        receipt,archive=self.vector('F1')
        with self.assertRaisesRegex(ValueError,'fixture'):m.entry_from_export('not-F1',receipt,archive)

if __name__=='__main__':unittest.main()

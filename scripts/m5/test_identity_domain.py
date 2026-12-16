"""Structural identity-domain vectors; no simulated pixel result is acceptance."""
import hashlib
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import zipfile
import api_author
import receiver_adapter as adapter

class IdentityDomainTests(unittest.TestCase):
    def vector(self,running,source='internal'):
        document=dict(id='unit-clock',elements=[dict(id='clock',kind='clock',properties=dict(source=source,running=running))],segments=[dict(id='in')])
        text=json.dumps(document).encode();manifest=dict(v_noplayout_designed=dict(documentId=document['id'],documentFile='noplayout.designed.json',documentHash=hashlib.sha256(text).hexdigest(),documentRevision=1))
        data=io.BytesIO()
        with zipfile.ZipFile(data,'w') as z:z.writestr('manifest.ograf.json',json.dumps(manifest));z.writestr('noplayout.designed.json',text)
        archive=data.getvalue();receipt=dict(evidence='real-edit-api',schemaValidated=True,operations=['documentCreate','previewLoad','documentSave','exportPrepare','artifactDownload','schemaReimport'],documentId=document['id'],revision=1,manifest=manifest,exportSha256=hashlib.sha256(archive).hexdigest())
        return receipt,archive
    def test_preflight_refuses_base_running_document_before_native_work(self):
        receipt,archive=self.vector(True)
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp);authored=root/'authored';(authored/'F4').mkdir(parents=True);out=root/'out';out.mkdir()
            (authored/'F4/export.zip').write_bytes(archive);(authored/'F4/receipt.json').write_text(json.dumps(receipt))
            from registry import entry_from_export
            (authored/'identity-registry.json').write_text(json.dumps(dict(documents=[entry_from_export('F4',receipt,archive)])))
            with patch.object(adapter,'build_bridge',return_value=Path('unit-bridge')),patch.object(adapter,'engine',side_effect=ValueError('native path reached without structural refusal')):
                with self.assertRaisesRegex(ValueError,'base-running internal clock'):
                    adapter.preflight(authored,root/'seed',root/'hook',out,['F4'])
    def test_receiver_bridge_refuses_same_document_before_judge(self):
        receipt,archive=self.vector(True)
        with tempfile.TemporaryDirectory() as tmp:
            case=Path(tmp);(case/'export.zip').write_bytes(archive);(case/'positive-source.json').write_text(json.dumps(dict(fixture='F4',receipt=receipt)))
            def old_run(*args,**kwargs):raise ValueError('judge reached without structural refusal')
            with patch.object(adapter,'quiet'),patch.object(adapter.subprocess,'run',side_effect=old_run):
                with self.assertRaisesRegex(ValueError,'base-running internal clock'):adapter.bridge(case,'pair',Path('unit-judge'))
    def test_paused_internal_and_data_clock_allowed_but_zip_binding_required(self):
        for running,source in [(False,'internal'),(True,'data')]:
            receipt,archive=self.vector(running,source)
            self.assertEqual(adapter.positive_document('F4',receipt,archive)['id'],'unit-clock')
            with self.assertRaisesRegex(ValueError,'hash'):adapter.positive_document('F4',dict(receipt,exportSha256='0'*64),archive)
    def test_unimplemented_four_plane_mode_cannot_silently_run_lossless_pair(self):
        receipt,archive=self.vector(False)
        with tempfile.TemporaryDirectory() as tmp:
            case=Path(tmp);(case/'export.zip').write_bytes(archive);(case/'positive-source.json').write_text(json.dumps(dict(fixture='F4',receipt=receipt)))
            with patch.object(adapter,'quiet'),patch.object(adapter.subprocess,'run',side_effect=ValueError('judge reached')):
                for mode in ('four','unrecognised'):
                    with self.subTest(mode=mode),self.assertRaisesRegex(ValueError,'unsupported capture bridge mode'):adapter.bridge(case,mode,Path('unit-judge'))
    def test_every_internal_fixture_clock_is_armed_by_boolean_in_event(self):
        font=dict(hash='a'*64,family='Unit vector',weight=600);assets=[dict(hash=h*64,asset=dict(mediaType='image/png',extension='png')) for h in 'bc']
        count=0
        for fixture in api_author.FIXTURES:
            doc=api_author.build_document(fixture,font,assets);tracks=next(s['tracks'] for s in doc['segments'] if s['kind']=='in')
            for element in doc['elements']:
                if element['kind']=='clock' and element['properties']['source']=='internal':
                    count+=1;self.assertIs(element['properties']['running'],False)
                    self.assertIn(dict(elementId=element['id'],property='running',keyframes=[dict(timeMs=0,value=True,easing=dict(kind='snap'))]),tracks)
        self.assertEqual(count,3)

if __name__=='__main__':unittest.main()

"""UNIT controls only: no generated frames qualify a producer or live transport."""
import copy,json,tempfile,unittest
from pathlib import Path
from unittest.mock import patch
import api_author
import receiver_adapter as adapter


def document(fixture):
    return api_author.build_document(fixture,dict(hash='a'*64,family='Unit',weight=600),[dict(hash=h*64,asset=dict(mediaType='image/png',extension='png')) for h in 'bc'])

class ProducerPlans(unittest.TestCase):
    def test_ndi_freezes_all_eight_in_required_order_and_existing_phase_plans(self):
        import ndi_matrix as m
        self.assertEqual(m.FIXTURES,('F4','F1','F2','F3','F5','F6','F7','F4-linked'))
        for fixture in m.FIXTURES:
            doc=document(fixture)
            self.assertEqual(m.phases(fixture,doc),adapter.phase_plans(fixture,doc))
    def test_matrix_covers_image_fits_seven_fields_and_real_custom_result(self):
        import native_matrix as m
        for fixture in ('F3','F5','F7'):
            doc=document(fixture);cases=m.case_plans(fixture,doc)
            self.assertTrue(cases)
            self.assertEqual(len({c['name'] for c in cases}),len(cases))
            self.assertTrue(all(c['request']['command']['skipAnimation'] is False for c in cases))
            if fixture=='F3':
                self.assertEqual(cases[-1]['editorData']['image'],'c'*64)
                self.assertEqual(set(cases[0]['fits']),{'contain','cover','stretch'})
            if fixture=='F5':self.assertEqual({c['fieldKind'] for c in cases},{'text','number','boolean','colour','choice','list','image'})
            if fixture=='F7':
                custom=cases[-1];self.assertEqual(custom['operations'][-1],['custom','10','changeRole'])
                self.assertEqual(custom['editorData']['role'],'Updated Role')
                self.assertNotEqual(custom['editorData']['role'],cases[0]['editorData']['role'])
    def test_unknown_or_nonprojectable_actions_refuse_instead_of_guessing(self):
        import native_matrix as m
        doc=document('F7');doc['actions'][0]['kind']='jumpToSegment'
        with self.assertRaisesRegex(ValueError,'STOP'):m.case_plans('F7',doc)
        doc=document('F3');doc['assets'].pop('c'*64)
        with self.assertRaises(ValueError):m.case_plans('F3',doc)
    def test_case_plans_derive_actual_ids_and_action_value_not_display_names(self):
        import native_matrix as m
        doc=document('F7');doc['fields'][1]['id']='actual-role';doc['actions'][0].update(id='real-action',fieldId='actual-role',value='Real result')
        for element in doc['elements']:
            for binding in element.get('bindings',{}).values():
                if binding['fieldId']=='role':binding['fieldId']='actual-role'
        case=m.case_plans('F7',doc)[-1]
        self.assertEqual(case['operations'][-1],['custom','10','real-action'])
        self.assertEqual(case['editorData']['actual-role'],'Real result')
    def test_data_capture_uses_real_loaded_hash_and_retains_actual_response(self):
        import hashlib
        from types import SimpleNamespace
        png=b'\x89PNG\r\n\x1a\nUNIT';requests=[]
        def request(op,method,path,body=None):
            requests.append((op,body))
            if op=='editorDocument':return dict(revision=1,document=dict(id='unit',raster={}))
            if op=='editorStart':return dict(leaseId='unit')
            if op=='editorData':
                if body.get('draftHash')!='real-loaded-hash':raise ValueError('real API requires draftHash')
                return dict(state='running',draftHash='real-loaded-hash')
            if op=='captureAtDecodedTime':return dict(m5IdentityAction=37,hash=hashlib.sha256(png).hexdigest(),downloadUrl='/api/v1/unit')
            if op=='captureArtifact':return png
            return {}
        with tempfile.TemporaryDirectory() as tmp,patch.object(adapter,'quiet'),patch('api_author.start_viewer',return_value=None),patch('api_author.stop_viewer'),patch('api_author.wait_loaded',return_value=dict(draftHash='real-loaded-hash')),patch.object(adapter,'check_disk'):
            out=Path(tmp)

            self.assertEqual(adapter.editor_capture(SimpleNamespace(request=request),out,dict(v_noplayout_designed=dict(documentId='unit',documentRevision=1)),'in',1,data={'x':2}),37)
            retained=json.loads((out/'editor-data-receipt.json').read_text())
            self.assertEqual(retained['request']['data'],{'x':2});self.assertEqual(retained['response']['draftHash'],'real-loaded-hash')


if __name__=='__main__':unittest.main()

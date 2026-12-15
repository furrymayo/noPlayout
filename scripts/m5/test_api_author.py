"""Logic-only negative controls; real API/CEF execution is a separate receipt."""
import unittest
import api_author as m
class ApiAuthorTests(unittest.TestCase):
    def test_reference_points_are_predeclared_not_chosen_from_received_pixels(self):
        self.assertEqual([p['name'] for p in m.reference_points('F7')],['empty','load','play','step','update','action','stop','clear'])
        self.assertEqual(len(m.reference_points('F6')),20)
        self.assertEqual([p['timeMs'] for p in m.reference_points('F4')],[0,10000,65000])
        self.assertEqual({p.get('field') for p in m.reference_points('F5')}-{None},{'text','number','boolean','colour','choice','list','image'})
    def test_authoring_uses_ordinary_private_origin_not_the_legacy_harness_router(self):
        self.assertEqual(m.engine_args('owned-engine'),['owned-engine'])
    def test_load_requires_identified_running_state_before_save(self):
        class Client:
            def __init__(self):self.calls=0;self.renewals=0
            def request(self,*args):
                if args[0]=='previewRenew':self.renewals+=1;return {}
                self.calls+=1
                return dict(state='starting') if self.calls==1 else dict(state='running',requestId='load',editSequence=1,documentRevision=0,draftHash='a'*64)
        client=Client();state=m.wait_loaded(client,'/lease',dict(requestId='load',editSequence=1,documentRevision=0))
        self.assertEqual(client.calls,2);self.assertEqual(state['draftHash'],'a'*64)
        self.assertEqual(client.renewals,2)
    def test_every_fixture_and_linked_variant_has_its_required_structure(self):
        font=dict(hash='a'*64,family='Unit vector',weight=600)
        assets=[dict(hash=h*64,asset=dict(mediaType='image/png',extension='png')) for h in 'bc']
        for fixture in ['F1','F2','F3','F4','F5','F6','F7','F4-linked']:
            doc=m.build_document(fixture,font,assets)
            self.assertTrue(doc['elements']);self.assertEqual(doc['formatVersion'],1)
            if fixture=='F1':self.assertTrue(any(e['kind']=='group' and e['properties']['mask']=='rectangle' for e in doc['elements']))
            if fixture=='F5':self.assertEqual({f['kind'] for f in doc['fields']},{'text','number','boolean','colour','choice','list','image'})
            if fixture=='F6':self.assertEqual(len(doc['segments']),4);self.assertEqual(len(doc['actions']),2)
            if fixture=='F7':self.assertEqual([e['transform']['opacity'] for e in doc['elements']],[0,0,0])
            if fixture=='F4-linked':self.assertEqual(doc['elements'][0]['properties']['valueUnit'],'s')
    def test_file_inventory_or_export_alone_is_not_real_api_authoring_proof(self):
        for receipt in ({},{'schemaValidated':True},{'schemaValidated':True,'operations':['documentCreate','documentSave','exportPrepare','artifactDownload']}):
            with self.assertRaises(ValueError):m.qualify(receipt)
if __name__=='__main__':unittest.main()

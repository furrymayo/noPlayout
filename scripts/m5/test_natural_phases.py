"""Frozen native phase planning; logic vectors, not captured-pixel evidence."""
import unittest
import api_author
import receiver_adapter as m
class NaturalPhaseTests(unittest.TestCase):
    def document(self,fixture):
        return api_author.build_document(fixture,dict(hash='a'*64,family='Unit vector',weight=600),[dict(hash=h*64,asset=dict(mediaType='image/png',extension='png')) for h in 'bc'])
    def test_f6_every_segment_has_five_fixed_points_and_natural_predecessors(self):
        phases=m.phase_plans('F6',self.document('F6'))
        self.assertEqual([p['segmentId'] for p in phases],['in','step1','step2','out'])
        for index,p in enumerate(phases):
            self.assertEqual(p['targets'],[0,250000,500000,750000,1000000])
            self.assertEqual(p['priorSteps'],list(range(index)))
            self.assertIs(p['request']['command']['skipAnimation'],False)
        self.assertEqual(phases[-1]['request']['command']['cmd'],'stop')
        self.assertEqual([p['request']['command']['goto'] for p in phases[:-1]],[0,1,2])
    def test_f4_keeps_declared_targets_and_other_baselines_keep_their_endpoint(self):
        self.assertEqual(m.phase_plans('F4',self.document('F4'))[0]['targets'],[0,10000000,65000000])
        for fixture in ('F1','F2','F3','F5','F7','F4-linked'):
            phases=m.phase_plans(fixture,self.document(fixture));self.assertEqual(len(phases),1);self.assertEqual(phases[0]['targets'],[1000000])
if __name__=='__main__':unittest.main()

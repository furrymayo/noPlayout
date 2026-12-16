"""Co-load producer admission/envelope controls; fake Health is UNIT only."""
import copy,json,tempfile,time,unittest
from pathlib import Path
from unittest.mock import Mock,patch


def health():
    return dict(channels=[dict(id=str(i),format=dict(width=1920,height=1080,rate_num=60000,rate_den=1001),ndi=dict(enabled=True,layout='fill_key',fill_type='shaped',senders=[dict(name='NOPLAYOUT M5 unit'+str(i)+' '+plane,kind=kind) for plane,kind in [('FILL','fill'),('KEY','key')]])) for i in (1,2)])

class CoLoadProducer(unittest.TestCase):
    def test_exact_health_sources_are_bound_and_live_names_refuse_before_spawn(self):
        import coload_receiver as m
        plan=m.sources(health());self.assertEqual(len(plan),2)
        self.assertEqual(plan[0]['sources'],['NOPLAYOUT M5 unit1 FILL','NOPLAYOUT M5 unit1 KEY'])
        for change in ('unowned','rate','missing-key','duplicate','layout'):
            value=health()
            if change=='unowned':value['channels'][1]['ndi']['senders'][0]['name']='NOPLAYOUT default'
            if change=='rate':value['channels'][1]['format']['rate_den']=1
            if change=='missing-key':value['channels'][0]['ndi']['senders'].pop()
            if change=='duplicate':value['channels'][1]=copy.deepcopy(value['channels'][0])
            if change=='layout':value['channels'][0]['ndi']['layout']=None
            with self.subTest(change=change),self.assertRaises(ValueError):m.sources(value)
    def test_snapshot_preserves_full_report_and_actual_min_plane_watermark(self):
        import coload_receiver as m
        now=int(time.time()*1000);report={'pass':True,'frames':600,'receiver':{'fillReceived':720,'keyReceived':720},'failures':[]}
        rows=[dict(source=n,rateNum=60000,rateDen=1001,report=report) for n in ('NOPLAYOUT M5 unit FILL','NOPLAYOUT M5 unit KEY')]
        envelope=dict(runId='unit',phase='baseline',writtenUnixMs=now-3000,sources=rows)
        with self.assertRaisesRegex(ValueError,'stale'):m.validate_envelope(envelope,'unit','baseline',{r['source'] for r in rows})
        envelope['writtenUnixMs']=now;self.assertEqual(m.validate_envelope(envelope,'unit','baseline',{r['source'] for r in rows}),envelope)
        for fault in ('run','source','false','empty'):
            value=copy.deepcopy(envelope)
            if fault=='run':value['runId']='other'
            if fault=='source':value['sources'][0]['source']='other'
            if fault=='false':value['sources'][0]['report']['pass']=False
            if fault=='empty':value['sources']=[]
            with self.subTest(fault=fault),self.assertRaises(ValueError):m.validate_envelope(value,'unit','baseline',{r['source'] for r in rows})

if __name__=='__main__':unittest.main()

"""Acceptance-only series orchestration. The lossless selector and judge are reused unchanged."""
from contextlib import ExitStack
import hashlib,json,shutil,uuid
from pathlib import Path
import receiver_adapter as adapter
from capture_storage import atomic_json,check_disk,SERIES_MIN_FREE,STEP_MIN_FREE,compact_dump
from reference_setup import prepare_reference


def certified_cases(authored,fixtures,planner):
    registry=json.loads((authored/'identity-registry.json').read_text());prepared=[]
    for fixture in fixtures:
        cert=json.loads((authored/fixture/'receipt.json').read_text());archive=authored/fixture/'export.zip'
        document=adapter.positive_document(fixture,cert,archive.read_bytes())
        entry=cert['identityRegistryEntry']
        if [r for r in registry['documents'] if r['documentId']==cert['documentId']]!=[entry]:raise ValueError('series registry differs from certified export')
        rate=document['raster']['frameRate']
        if rate!={'numerator':60000,'denominator':1001}:raise ValueError('series requires certified 1080p59.94 rate')
        if (document['raster']['width'],document['raster']['height'])!=(1920,1080):raise ValueError('series requires full 1920x1080 raster')
        for index,phase in enumerate(planner(fixture,document)):
            plan=dict(fixture=entry['fixture'],revision=cert['revision'],segment=entry['segments'][phase['segmentId']],durationUs=phase['durationUs'],targets=phase['targets'],rateNum=rate['numerator'],rateDen=rate['denominator'])
            prepared.append(dict(fixture=fixture,name=phase.get('name',phase['segmentId']),phase=phase,plan=plan,certificate=cert,exportSha256=cert['exportSha256']))
    return prepared


def succeeded(response):
    seq=response.get('dispatched',{}).get('seq');result=response.get('result',{})
    if type(seq) is not int or not 0<=seq<=0xffffffff or result.get('seq')!=seq or result.get('statusCode')!=200:raise ValueError('matrix actual dispatch/result refused')


def _run_cases(authored,seed,hook,pair_executable,out,prepared,bundle=None,ndi_executable=None,judge_executable=None):
    # No output reuse, Cargo invocation, developer target discovery, or per-target retry.
    if not prepared:raise ValueError('empty capture series refused')
    check_disk(out,SERIES_MIN_FREE)
    atomic_json(out/'series-plan.json',dict(entryMode='natural',acquisition=adapter.ACQUISITION_RULE,registrySha256=hashlib.sha256((authored/'identity-registry.json').read_bytes()).hexdigest(),cases=prepared,scope='all-fixture four-plane NDI' if ndi_executable else 'data/action-result native lossless matrix'))
    results=[]
    for item in prepared:
        check_disk(out,STEP_MIN_FREE)
        fixture=item['fixture'];phase=item['phase'];plan=item['plan'];cert=item['certificate'];archive=authored/fixture/'export.zip'
        if not item['name'] or item['name'] in ('.','..') or Path(item['name']).parts!=(item['name'],) or any(c in item['name'] for c in ('\\',':')):raise ValueError('unsafe capture case path')
        folder=out/fixture;folder.mkdir(exist_ok=True);case=folder/item['name'];case.mkdir(exist_ok=False)
        program=case/'program';program.mkdir();source='NOPLAYOUT M5 '+uuid.uuid4().hex
        try:
            with adapter.engine(hook,adapter.profile_path(fixture),authored/'identity-registry.json',program,seed,bundle=bundle,ndi_source=source if ndi_executable else None) as (_,ctl):
                imported=ctl('import',archive);atomic_json(program/'program-import-receipt.json',imported)
                def load():
                    args=['load','10',imported['manifestUrl']]
                    if phase.get('loadData'):args+=['--data',json.dumps(phase['loadData'],sort_keys=True)]
                    response=ctl(*args);atomic_json(program/'load-receipt.json',dict(arguments=args,response=response));succeeded(response)
                    for step in phase['priorSteps']:
                        request=adapter.natural_request(step);response=ctl.request(request)
                        receipt=dict(entryMode='natural',request=request,response=response)
                        atomic_json(program/('prior-'+str(step)+'.json'),receipt);adapter.positive_entry(receipt)
                    for index,args in enumerate(phase.get('operations',[])):
                        response=ctl(*args);atomic_json(program/('operation-'+str(index)+'.json'),dict(arguments=args,response=response));succeeded(response)
                ndi_child=None
                with ExitStack() as transports:
                    if ndi_executable:
                        from ndi_front import owned_transport
                        adapter.quiet()
                        ndi_child=transports.enter_context(owned_transport(ndi_executable,case/'program-receiver','receive',source=source,programSelection=str(program/'selection.json'),**plan))
                    try:
                        played,samples=adapter.natural_samples(program,ctl,pair_executable,plan,before_play=load,entry_request=phase['request'])
                        if len(samples)!=len(plan['targets']):raise ValueError('capture series did not retain every frozen target')
                        if ndi_executable:
                            from ndi_matrix import wait_candidates
                            wait_candidates(ndi_child,case/'program-receiver',samples)
                    finally:
                        if fixture=='F6':adapter.record_phase_cadence(program,plan)
        finally:
            if (program/'dump').is_dir():
                adapter.quiet();storage=compact_dump(program/'dump');atomic_json(program/'storage-receipt.json',storage)
                if storage.get('verdict')!='PASS' or storage.get('verified') is not True or storage.get('rawRemoved') is not True:raise ValueError('closed phase dump compaction not verified')
        # Dumping engine is closed and compaction verified before any reference work.
        reference=case/'reference-source';reference.mkdir();check_disk(out,STEP_MIN_FREE)
        with adapter.engine(hook,adapter.profile_path(fixture),authored/'identity-registry.json',reference,seed,dumping=False,bundle=bundle) as (client,ctl):
            prepare_reference(client,ctl,archive,cert,imported,reference)
            for selected in samples:
                check_disk(out,STEP_MIN_FREE);sample=program/selected['directory'];observed=selected['decoded']
                expected=dict(fixture=plan['fixture'],revision=plan['revision'],segment=plan['segment'],action=played['dispatched']['seq'],timeUs=observed['timeUs'])
                if not adapter.acquisition_eligible(observed,plan['fixture'],plan['revision'],plan['segment'],selected['targetUs'],plan['durationUs'],plan['rateNum'],plan['rateDen'],action=expected['action'],next_target=selected['nextTargetUs']):raise ValueError('series selection outside frozen window')
                atomic_json(sample/'sender-receipt.json',json.loads((program/'entry-receipt.json').read_text()))
                shutil.copy2(archive,sample/'export.zip');atomic_json(sample/'positive-source.json',dict(fixture=fixture,receipt=cert))
                action=adapter.editor_capture(client,sample,cert['manifest'],phase['segmentId'],observed['timeUs'],data=phase.get('editorData'))
                atomic_json(sample/'sample.json',dict(expected=expected,expectedEditorAction=action,targetUs=observed['timeUs'],rateNum=plan['rateNum'],rateDen=plan['rateDen']))
                atomic_json(sample/'acquisition-receipt.json',dict(declaredTargetUs=selected['targetUs'],actualTimeUs=observed['timeUs'],offsetUs=observed['timeUs']-selected['targetUs'],comparisonTargetUs=observed['timeUs'],nextTargetUs=selected['nextTargetUs'],decoded=observed,firstPaintOffsetUs=selected['firstPaintOffsetUs'],acquisition=adapter.ACQUISITION_RULE))
                lossless=adapter.bridge(sample,'pair',pair_executable)
                row=dict(fixture=fixture,case=item['name'],targetUs=selected['targetUs'],decoded=observed,lossless=lossless,status='LOSSLESS_ONLY')
                results.append(row);atomic_json(out/'results.json',results)
                if lossless['verdict']!='PASS':raise ValueError('series lossless prerequisite failed; first sample retained; no resample')
                if ndi_executable:
                    from ndi_matrix import compare
                    row['ndi']=compare(ndi_executable,pair_executable,judge_executable,case,sample,expected,action)
                    row['status']='PASS';atomic_json(out/'results.json',results)
    atomic_json(out/'summary.json',dict(status='PASS',scope='four-plane NDI matrix' if ndi_executable else 'native lossless state-result matrix; not NDI',results=results,qualification=False))
    return results


def run_cases(authored,seed,hook,pair_executable,out,prepared,bundle=None,ndi_executable=None,judge_executable=None):
    from capture_storage import DiskStop
    from reference_setup import SetupStop
    try:return _run_cases(authored,seed,hook,pair_executable,out,prepared,bundle,ndi_executable,judge_executable)
    except (DiskStop,SetupStop) as error:
        atomic_json(out/'stop.json',error.details);raise
    except (ValueError,OSError) as error:
        atomic_json(out/'stop.json',dict(status='STOP',qualification=False,reasonType=type(error).__name__,retained=True,resampled=False));raise

#!/usr/bin/env python3
"""Certified F3/F5/F7 pre-entry data/action result matrix; no product modifications.
Actual ctl updates/customs complete before a fresh natural entry. This proves their
resulting state, not transient update animation or a post-entry action identity.
"""
import argparse,copy,json
from pathlib import Path
from typing import Any
import receiver_adapter as adapter


def one(items,reason):
    if len(items)!=1:raise ValueError('MATRIX_STOP: '+reason)
    return items[0]


def case_plans(fixture,document) -> list[dict[str,Any]]:
    fields=document['fields'];defaults={f['id']:copy.deepcopy(f['default']) for f in fields}
    if len(defaults)!=len(fields):raise ValueError('MATRIX_STOP: duplicate field IDs')
    phase=adapter.phase_plans(fixture,document)[0]
    if phase['priorSteps']:raise ValueError('MATRIX_STOP: unexpected initial phase')
    def case(name,data,operations,**extra) -> dict[str,Any]:
        return dict(copy.deepcopy(phase),name=name,fixture=fixture,editorData=dict(copy.deepcopy(defaults),**data),operations=operations,loadData=copy.deepcopy(defaults),**extra)
    def alternate(field):
        choices=[h for h in document['assets'] if h!=field['default']]
        return one(choices,'exactly two certified image assets required')
    if fixture=='F3':
        image=one([f for f in fields if f['kind']=='image'],'one image field required')
        fits=[e['properties']['fit'] for e in document['elements'] if e['kind']=='image' and not e['bindings']]
        if set(fits)!={'contain','cover','stretch'}:raise ValueError('MATRIX_STOP: certified image fit coverage differs')
        data={image['id']:alternate(image)}
        return [case('fits-default',{},[],fits=fits),case('image-swap',data,[['update','10',json.dumps(data,sort_keys=True)]],fits=fits)]
    if fixture=='F5':
        kinds=('text','number','boolean','colour','choice','list','image');cases=[]
        for kind in kinds:
            field=one([f for f in fields if f['kind']==kind],'one '+kind+' field required');id=field['id']
            value={'text':'Changed Player','number':640,'boolean':True,'colour':'#ffff00','list':['Changed list']}.get(kind)
            if kind=='choice':value=one([c['value'] for c in field['choices'] if c['value']!=field['default']],'one alternate choice required')
            if kind=='image':value=alternate(field)
            if value==field['default']:raise ValueError('MATRIX_STOP: changed field equals default')
            data={id:value}
            if kind=='boolean':
                text=one([f for f in fields if f['kind']=='text'],'one text field required')
                data[text['id']]='1234567890123456789012345678901234567890'
            cases.append(case('field-'+kind,data,[['update','10',json.dumps(data,sort_keys=True)]],fieldKind=kind))
        return cases
    if fixture=='F7':
        action=one(document['actions'],'one certified F7 action required')
        if action['kind']!='setField':raise ValueError('MATRIX_STOP: action state cannot be projected through existing editor data API')
        field=one([f for f in fields if f['id']==action['fieldId'] and f['kind']=='text'],'action must target one real text field')
        if document['updateTransitions']:raise ValueError('MATRIX_STOP: transition history cannot be projected by canonical data capture')
        update={field['id']:'Remote Role'};result={field['id']:action['value']}
        if result==update or action['value']==field['default']:raise ValueError('MATRIX_STOP: custom result is not distinct')
        ops=[['update','10',json.dumps(update,sort_keys=True)]]
        return [case('update',update,ops),case('action-result',result,ops+[['custom','10',action['id']]],actionProjection=dict(kind='setField',id=action['id'],fieldId=field['id'],value=action['value'],scope='result projected via real editor setData, not an editor custom-action invocation'))]
    raise ValueError('MATRIX_STOP: unsupported fixture')


def run(authored,seed,hook,pair_executable,out,bundle=None):
    from capture_series import certified_cases,run_cases
    prepared=certified_cases(authored,('F3','F5','F7'),case_plans)
    return run_cases(authored,seed,hook,pair_executable,out,prepared,bundle=bundle)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    for key in ('authored','seed','hook','pair-executable','output'):p.add_argument('--'+key,type=Path,required=True)
    args=p.parse_args();args.output.mkdir(parents=True,exist_ok=False)
    run(args.authored,args.seed,args.hook,args.pair_executable,args.output)

if __name__=='__main__':main()

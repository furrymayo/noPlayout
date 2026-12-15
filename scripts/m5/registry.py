#!/usr/bin/env python3
"""ADR0184 registry from real own-export receipts; no label/UUID-prefix inference.
The small validator interprets the actual checked-in schema's used vocabulary and
fails on unsupported schema keywords. No new validation dependency is introduced.
"""
import argparse
import hashlib
import io
import json
from pathlib import Path
import zipfile

ROOT=Path(__file__).resolve().parents[2]
FIXTURE_IDS={'F1':1,'F2':2,'F3':3,'F4':4,'F5':5,'F6':6,'F7':7,'F4-linked':8}

def require(ok,reason):
    if not ok:raise ValueError('registry: '+reason)

def pairs(items):
    result={}
    for key,value in items:
        require(key not in result,'duplicate JSON member');result[key]=value
    return result

def parse(data):
    try:return json.loads(data,object_pairs_hook=pairs)
    except (UnicodeError,json.JSONDecodeError):raise ValueError('registry: invalid JSON') from None

def schema():return parse((ROOT/'schemas/m5-identity-registry-v1.schema.json').read_bytes())

def validate(value,definition):
    known={'$schema','title','$comment','type','additionalProperties','required','properties','const','items','minimum','maximum'}
    require(isinstance(definition,dict) and set(definition)<=known,'schema vocabulary unsupported')
    if 'const' in definition:require(value==definition['const'],'schema constant differs')
    kind=definition.get('type')
    if kind=='object':
        require(type(value) is dict,'schema object required')
        require(set(definition.get('required',[]))<=set(value),'schema missing required field')
        properties=definition.get('properties',{});additional=definition.get('additionalProperties',True)
        for key,item in value.items():
            if key in properties:validate(item,properties[key])
            elif isinstance(additional,dict):validate(item,additional)
            else:require(additional is True,'schema unknown field')
    elif kind=='array':
        require(type(value) is list,'schema array required')
        for item in value:validate(item,definition['items'])
    elif kind=='string':require(type(value) is str,'schema string required')
    elif kind=='integer':
        require(type(value) is int,'schema integer required')
        require(('minimum' not in definition or value>=definition['minimum']) and ('maximum' not in definition or value<=definition['maximum']),'schema range violation')
    elif kind is not None:require(False,'schema type unsupported')

def u32(value,name):
    require(type(value) is int and 0<=value<=0xffffffff,name+' outside u32 range')
    return value

def checked_action(value):return u32(value,'action')

def entry_from_export(fixture,receipt,archive):
    from api_author import qualify
    require(fixture in FIXTURE_IDS,'unknown fixture')
    try:qualify(receipt)
    except (ValueError,AttributeError,TypeError):raise ValueError('registry: real authoring receipt required') from None
    revision=u32(receipt.get('revision'),'revision')
    require(hashlib.sha256(archive).hexdigest()==receipt.get('exportSha256'),'export hash mismatch')
    try:
        with zipfile.ZipFile(io.BytesIO(archive)) as z:
            names=z.namelist();require(len(names)==len(set(names)),'duplicate archive member')
            manifests=[n for n in names if n.endswith('.ograf.json')]
            require(len(manifests)==1 and 'noplayout.designed.json' in names,'missing own-export document')
            require(z.getinfo(manifests[0]).file_size<=4*1024*1024 and z.getinfo('noplayout.designed.json').file_size<=4*1024*1024,'oversized exported document')
            manifest=parse(z.read(manifests[0]));text=z.read('noplayout.designed.json');document=parse(text)
    except (OSError,zipfile.BadZipFile,KeyError):raise ValueError('registry: invalid own-export archive') from None
    require(manifest==receipt.get('manifest'),'receipt manifest mismatch')
    marker=manifest.get('v_noplayout_designed',{})
    require(marker.get('documentFile')=='noplayout.designed.json','missing own-export document marker')
    require(marker.get('documentHash')==hashlib.sha256(text).hexdigest(),'document hash mismatch')
    document_id=document.get('id')
    require(type(document_id) is str and bool(document_id) and document_id==receipt.get('documentId')==marker.get('documentId'),'document identity mismatch')
    require(u32(marker.get('documentRevision'),'revision')==revision,'document revision mismatch')
    segments=document.get('segments');require(isinstance(segments,list) and 1<=len(segments)<=255,'missing/out-of-range authored segments')
    mapping={}
    for position,segment in enumerate(segments,1):
        id=segment.get('id') if isinstance(segment,dict) else None
        require(type(id) is str and bool(id),'missing authored segment id')
        require(id not in mapping,'duplicate authored segment id');mapping[id]=position
    entry=dict(documentId=document_id,fixture=FIXTURE_IDS[fixture],segments=mapping)
    if 'identityRegistryEntry' in receipt:require(receipt['identityRegistryEntry']==entry,'receipt registry entry differs')
    validate(entry,schema()['properties']['documents']['items'])
    return entry

def assemble(entries):
    doc=dict(format='m5-identity-registry/1',documents=entries);validate(doc,schema())
    documents=set();fixtures=set()
    for entry in entries:
        require(entry['documentId'] not in documents,'duplicate document id')
        require(entry['fixture'] not in fixtures,'duplicate fixture id')
        require(bool(entry['segments']),'missing segment ids')
        require(all(type(id) is str and bool(id) for id in entry['segments']),'missing segment id')
        values=list(entry['segments'].values());require(len(set(values))==len(values),'duplicate segment byte')
        documents.add(entry['documentId']);fixtures.add(entry['fixture'])
    require(fixtures==set(FIXTURE_IDS.values()),'missing fixture receipts')
    return dict(doc,documents=sorted(entries,key=lambda row:row['fixture']))

def write_from_run(directory):
    result=parse((directory/'result.json').read_bytes())
    rows=result.get('fixtures');require(isinstance(rows,list),'missing real authoring run')
    names=[row.get('fixture') for row in rows]
    require(len(names)==len(set(names)) and set(names)==set(FIXTURE_IDS),'duplicate/missing authoring fixture')
    entries=[];sources=[]
    for row in rows:
        require(row.get('status')=='PASS','authoring fixture did not pass')
        fixture=row['fixture'];case=directory/fixture;receipt=parse((case/'receipt.json').read_bytes());archive=(case/'export.zip').read_bytes()
        require('identityRegistryEntry' in receipt,'missing receipt registry entry; re-author, do not relabel')
        entry=entry_from_export(fixture,receipt,archive)
        require(row.get('exportSha256')==receipt['exportSha256'],'run export hash differs')
        entries.append(entry);sources.append(dict(fixture=fixture,documentId=entry['documentId'],revision=receipt['revision'],exportSha256=receipt['exportSha256']))
    doc=assemble(entries);data=(json.dumps(doc,sort_keys=True,indent=2)+'\n').encode()
    path=directory/'identity-registry.json'
    with path.open('xb') as stream:stream.write(data)
    proof=dict(format='m5-identity-registry-receipt/1',head=result['head'],registrySha256=hashlib.sha256(data).hexdigest(),schemaSha256=hashlib.sha256((ROOT/'schemas/m5-identity-registry-v1.schema.json').read_bytes()).hexdigest(),documents=sources)
    with (directory/'identity-registry-receipt.json').open('x') as stream:json.dump(proof,stream,indent=2);stream.write('\n')
    return proof

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('authoring_run',type=Path);args=p.parse_args()
    print(json.dumps(write_from_run(args.authoring_run),indent=2))

if __name__=='__main__':
    try:main()
    except ValueError as error:
        import sys
        print(str(error),file=sys.stderr);sys.exit(1)
    except (OSError,TypeError,KeyError):
        import sys
        print('registry: missing or malformed authoring artifact',file=sys.stderr);sys.exit(1)

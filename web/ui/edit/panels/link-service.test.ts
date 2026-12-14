import {describe,expect,it,vi} from 'vitest';
import example from '../../../../fixtures/designed/contract-example/document.json';
import type {Document} from '../../../shared/designed';
import {createLinkImpactService,decodeLinkImpact,LINK_IMPACT_ROUTE} from '../fields/link-service';
import {wireBodies} from './testing/link-impact-cases';
import noShow from '../fields/__fixtures__/link-impact/no-show-open.json';
import resolving from '../fields/__fixtures__/link-impact/linked-resolving.json';
import idBreak from '../fields/__fixtures__/link-impact/break-id.json';
import kindBreak from '../fields/__fixtures__/link-impact/break-kind.json';
import choiceBreak from '../fields/__fixtures__/link-impact/break-choices.json';
import deletedBreak from '../fields/__fixtures__/link-impact/break-deleted.json';
import notFound from '../fields/__fixtures__/link-impact/not-found.json';
import invalid from '../fields/__fixtures__/link-impact/invalid-request.json';
const document=()=>structuredClone(example)as Document;
const response=(body:unknown,status=200)=>new Response(JSON.stringify(body),{status,headers:{'content-type':status===200?'application/json':'application/problem+json'}});
describe('E 5229303 recorded real-router link-impact bodies; labelled source-derived gaps',()=>{
  it.each([noShow,resolving,idBreak,kindBreak,choiceBreak,deletedBreak,notFound,invalid])('replays recorded $case through the bounded HTTP adapter',async recording=>{
    const draft=('draft' in recording.request.body?recording.request.body.draft:example)as Document;
    const transport=vi.fn(async()=>response(recording.response.body,recording.response.status));const result=await createLinkImpactService(transport).inspect(draft,new AbortController().signal);expect(transport).toHaveBeenCalledOnce();
    if(recording.response.status!==200){expect(result).toEqual({ok:false,error:recording.response.body});return;}
    expect(result.ok).toBe(true);if(!result.ok)throw new Error('Recorded success refused');
    const body=recording.response.body as{showId:string|null;uses:unknown[];breaks:Record<string,unknown>[]};
    const reasons:Record<string,string>={'break-id':'the id changes','break-kind':"its format doesn't fit a Text field",'break-choices':'no choice matches "1ST"','break-deleted':'the field is deleted'};
    expect(result.value.showId).toBe(body.showId);expect(result.value.uses).toEqual(body.uses);expect(result.value.breaks).toEqual(body.breaks.map(({detail:_detail,fieldKind:_fieldKind,...use})=>({...use,reason:reasons[recording.case]})));
    const[path,init]=transport.mock.calls[0]as unknown as[string,RequestInit];expect(path).toBe(recording.request.path);expect(JSON.parse(init.body as string)).toEqual(recording.request.body);
  });
  it('sends only the strict draft body at the encoded document path and snapshots the input',async()=>{
    const transport=vi.fn(async()=>response(noShow.response.body)),draft=document();draft.id='graphic/with % path';
    const result=await createLinkImpactService(transport).inspect(draft,new AbortController().signal);
    expect(result).toEqual({ok:true,value:{showId:null,uses:[],breaks:[]}});expect(LINK_IMPACT_ROUTE).toEqual({method:'POST',path:'/api/v1/editor/documents/{id}/link-impact'});
    const[path,init]=transport.mock.calls[0]as unknown as [string,RequestInit];expect(path).toBe('/api/v1/editor/documents/graphic%2Fwith%20%25%20path/link-impact');expect(init.method).toBe('POST');expect(JSON.parse(init.body as string)).toEqual({draft});expect(init.signal).toBeInstanceOf(AbortSignal);expect(Object.keys(init.headers!)).toEqual(['accept','content-type']);
  });
  it('source-derived gap: keeps saved labels and unresolved uses, including missing variables, without making new breaks',()=>{
    const result=decodeLinkImpact(wireBodies.links,document());expect(result.uses).toHaveLength(2);expect(result.uses[0]).toMatchObject({fieldLabel:'Saved headline',resolves:true,format:'identity',variableType:'text'});expect(result.uses[1]).toMatchObject({resolves:false,variableType:null,variableName:'Variable not found'});expect(result.breaks).toEqual([]);
  });
  it.each([idBreak,deletedBreak,choiceBreak,kindBreak])('maps recorded $case facts to wording without running a link resolver',recording=>{
    const reasons:Record<string,string>={'break-id':'the id changes','break-deleted':'the field is deleted','break-choices':'no choice matches "1ST"','break-kind':"its format doesn't fit a Text field"};
    expect(decodeLinkImpact(recording.response.body,recording.request.body.draft as Document).breaks[0].reason).toBe(reasons[recording.case]);
  });
  it('source-derived gap: preserves a long current Choice value without failure or truncation',()=>{
    const detail='x'.repeat(2048),body=structuredClone(choiceBreak.response.body);body.breaks[0].detail=detail;
    expect(decodeLinkImpact(body,choiceBreak.request.body.draft as Document).breaks[0].reason).toBe(`no choice matches "${detail}"`);
  });
  it('source-derived gap: never promotes an already-unresolved use repeated in breaks',()=>{
    const body=structuredClone(idBreak.response.body);body.uses.find(u=>u.fieldId===body.breaks[0].fieldId)!.resolves=false;body.breaks[0].resolves=false;expect(decodeLinkImpact(body,idBreak.request.body.draft as Document).breaks).toEqual([]);
  });
  it.each([404,422])('retains the editor problem envelope for status %s and never treats it as an empty success',async status=>{
    const body=status===404?notFound.response.body:invalid.response.body;const result=await createLinkImpactService(async()=>response(body,status)).inspect(document(),new AbortController().signal);expect(result).toEqual({ok:false,error:body});
  });
  it('rejects an aborted request promptly even when the transport ignores cancellation',async()=>{
    const controller=new AbortController(),transport=vi.fn((_path:string,_init:RequestInit)=>new Promise<Response>(()=>{}));const pending=createLinkImpactService(transport).inspect(document(),controller.signal);controller.abort();const result=await pending;expect(result.ok).toBe(false);expect(transport.mock.calls[0][1].signal?.aborted).toBe(true);
    const called=vi.fn(async()=>response(noShow.response.body));expect((await createLinkImpactService(called).inspect(document(),controller.signal)).ok).toBe(false);expect(called).not.toHaveBeenCalled();
  });
  it('source-derived gap: refuses malformed/mismatched machine facts instead of authorizing Save',async()=>{
    for(const body of [{}, {...noShow.response.body,uses:'not a list'}, {...idBreak.response.body,breaks:[{...idBreak.response.body.breaks[0],control:'future'}]}, {...resolving.response.body,uses:[{...resolving.response.body.uses[0],format:'new-unknown-format'}]}]){
      const result=await createLinkImpactService(async()=>response(body)).inspect(document(),new AbortController().signal);expect(result.ok).toBe(false);
    }
  });
  it('bounds response bytes, refuses invalid JSON and logs no raw server or transport text',async()=>{
    const log=vi.spyOn(console,'warn').mockImplementation(()=>{});
    try{for(const body of ['not json',' '.repeat(4_194_305)]){expect((await createLinkImpactService(async()=>new Response(body,{headers:{'content-type':'application/json'}})).inspect(document(),new AbortController().signal)).ok).toBe(false);}
      expect((await createLinkImpactService(async()=>{throw new Error('private transport diagnostic');}).inspect(document(),new AbortController().signal)).ok).toBe(false);expect(JSON.stringify(log.mock.calls)).not.toContain('private transport diagnostic');
    }finally{log.mockRestore();}
  });
});

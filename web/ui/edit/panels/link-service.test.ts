import {describe,expect,it,vi} from 'vitest';
import example from '../../../../fixtures/designed/contract-example/document.json';
import type {Document} from '../../../shared/designed';
import {createLinkImpactService,decodeLinkImpact,LINK_IMPACT_ROUTE} from '../fields/link-service';
import {wireBodies} from './testing/link-impact-cases';
const document=()=>structuredClone(example)as Document;
const response=(body:unknown,status=200)=>new Response(JSON.stringify(body),{status,headers:{'content-type':status===200?'application/json':'application/problem+json'}});
describe('E dec20b5 link-impact HTTP adapter — source-derived fixtures, not live recordings (D11)',()=>{
  it('sends only the strict draft body at the encoded document path and snapshots the input',async()=>{
    const transport=vi.fn(async()=>response(wireBodies.empty)),draft=document();draft.id='graphic/with % path';
    const result=await createLinkImpactService(transport).inspect(draft,new AbortController().signal);
    expect(result).toEqual({ok:true,value:{showId:null,uses:[],breaks:[]}});expect(LINK_IMPACT_ROUTE).toEqual({method:'POST',path:'/api/v1/editor/documents/{id}/link-impact'});
    const[path,init]=transport.mock.calls[0]as unknown as [string,RequestInit];expect(path).toBe('/api/v1/editor/documents/graphic%2Fwith%20%25%20path/link-impact');expect(init.method).toBe('POST');expect(JSON.parse(init.body as string)).toEqual({draft});expect(init.signal).toBeInstanceOf(AbortSignal);expect(Object.keys(init.headers!)).toEqual(['accept','content-type']);
  });
  it('keeps saved labels and unresolved uses, including missing variables, without making new breaks',()=>{
    const result=decodeLinkImpact(wireBodies.links,document());expect(result.uses).toHaveLength(2);expect(result.uses[0]).toMatchObject({fieldLabel:'Saved headline',resolves:true,format:'identity',variableType:'text'});expect(result.uses[1]).toMatchObject({resolves:false,variableType:null,variableName:'Missing variable'});expect(result.breaks).toEqual([]);
  });
  it('maps flattened id/deleted/choices/kind facts to wording without running a link resolver',()=>{
    const draft=document(),base=wireBodies.renamed.breaks[0];
    expect(decodeLinkImpact(wireBodies.renamed,draft).breaks[0].reason).toBe('the id changes');
    const broken=(control:string,detail:string,fieldKind:string|null)=>({...wireBodies.renamed,breaks:[{...base,control,detail,fieldKind}]});
    expect(decodeLinkImpact(broken('deleted','',null),draft).breaks[0].reason).toBe('the field is deleted');
    const choicesDraft=document();choicesDraft.fields[0]={id:'headline',label:'Headline',required:true,kind:'choice',choices:[{value:'Home',label:'Home'},{value:'Away',label:'Away'}],default:'Home'};
    const choicesBody={...broken('choices','1ST','choice'),uses:wireBodies.renamed.uses.map(u=>({...u,format:'match-choice'})),breaks:[{...base,format:'match-choice',control:'choices',detail:'1ST',fieldKind:'choice'}]};
    expect(decodeLinkImpact(choicesBody,choicesDraft).breaks[0].reason).toBe('no choice matches "1ST"');
    expect(decodeLinkImpact(broken('kind','match-choice','text'),draft).breaks[0].reason).toBe("its format doesn't fit a Text field");
  });
  it('preserves a long current Choice value rather than failing or truncating a valid machine detail',()=>{
    const detail='x'.repeat(2048),base={...wireBodies.renamed.uses[0],fieldId:'alignment',fieldLabel:'Saved alignment',format:'match-choice'};
    const body={...wireBodies.renamed,uses:[base],breaks:[{...base,control:'choices',detail,fieldKind:'choice'}]};
    expect(decodeLinkImpact(body,document()).breaks[0].reason).toBe(`no choice matches "${detail}"`);
  });
  it('never promotes an already-unresolved use into a new break even if repeated in breaks',()=>{
    const body=structuredClone(wireBodies.renamed);body.uses[0].resolves=false;body.breaks[0].resolves=false;expect(decodeLinkImpact(body,document()).breaks).toEqual([]);
  });
  it.each([404,422])('retains the editor problem envelope for status %s and never treats it as an empty success',async status=>{
    const body=status===404?wireBodies.notFound:wireBodies.invalid;const result=await createLinkImpactService(async()=>response(body,status)).inspect(document(),new AbortController().signal);expect(result).toEqual({ok:false,error:body});
  });
  it('rejects an aborted request promptly even when the transport ignores cancellation',async()=>{
    const controller=new AbortController(),transport=vi.fn((_path:string,_init:RequestInit)=>new Promise<Response>(()=>{}));const pending=createLinkImpactService(transport).inspect(document(),controller.signal);controller.abort();const result=await pending;expect(result.ok).toBe(false);expect(transport.mock.calls[0][1].signal?.aborted).toBe(true);
    const called=vi.fn(async()=>response(wireBodies.empty));expect((await createLinkImpactService(called).inspect(document(),controller.signal)).ok).toBe(false);expect(called).not.toHaveBeenCalled();
  });
  it('refuses malformed/mismatched machine facts instead of authorizing Save',async()=>{
    for(const body of [{}, {...wireBodies.empty,uses:'not a list'}, {...wireBodies.renamed,breaks:[{...wireBodies.renamed.breaks[0],control:'future'}]}, {...wireBodies.links,uses:[{...wireBodies.links.uses[0],format:'new-unknown-format'}]}]){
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

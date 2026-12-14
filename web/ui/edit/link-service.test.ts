import {afterEach,expect,it,vi} from 'vitest';
import type {Document} from '../../shared/designed';
import fixture from '../../../fixtures/designed/contract-example/document.json';
import {createLinkImpactService,type FormatLinkImpact} from './model/link-impact';
import {configureApi,resetApi} from '../lib/api';
const document=structuredClone(fixture) as Document;
const use={itemId:'item',itemName:'Lower third',takeId:20,fieldId:'headline',fieldLabel:'Headline',variableId:'variable',variableName:'Title',variableType:'text',format:'identity',resolves:true};
const format=vi.fn<FormatLinkImpact>((uses,breaks)=>({uses,breaks:breaks.map(b=>({...b,reason:'U2-test-wording'}))}));
afterEach(()=>{format.mockClear();resetApi();});
it('uses E machine facts and delegates every break sentence to U2 without evaluating compatibility',async()=>{
  const request=vi.fn(async()=>({showId:'show',uses:[use],breaks:[{...use,control:'kind',detail:'identity',fieldKind:'number'}]}));
  const signal=new AbortController().signal,result=await createLinkImpactService(format,request).inspect(document,signal);
  expect(request).toHaveBeenCalledWith(document,signal);expect(format).toHaveBeenCalledOnce();expect(format.mock.calls[0][1][0]).toMatchObject({control:'kind',detail:'identity'});
  expect(result.ok&&result.value.breaks[0].reason).toBe('U2-test-wording');expect(document).toEqual(fixture);
});
it('does not turn a malformed or cancelled inspection into an empty successful report',async()=>{
  for(const response of [{uses:null,breaks:[]},{showId:null,uses:[],breaks:[{...use,control:'deleted',detail:''}]},{showId:'show',uses:[use],breaks:[{...use,control:'unexpected',detail:''}]}]){
    expect((await createLinkImpactService(format,async()=>response).inspect(document,new AbortController().signal)).ok).toBe(false);
  }
  const abort=new AbortController();const request=vi.fn(async()=>{abort.abort();return{showId:null,uses:[],breaks:[]};});expect((await createLinkImpactService(format,request).inspect(document,abort.signal)).ok).toBe(false);expect(format).not.toHaveBeenCalled();
});
it('uses a bracketed missing-variable label rather than exposing an internal id',async()=>{
  const result=await createLinkImpactService(format,async()=>({showId:'show',uses:[{...use,variableName:null,variableType:null,resolves:false}],breaks:[]})).inspect(document,new AbortController().signal);
  expect(result.ok&&result.value.uses[0].variableName).toBe('[wording:edit.variableUnavailable]');
});
it('calls the published E route with the exact draft wrapper, encoded id, signal and no mutation retry',async()=>{
  const fetch=vi.fn(async()=>new Response(JSON.stringify({showId:null,uses:[],breaks:[]}),{headers:{'content-type':'application/json'}}));
  configureApi({origin:()=> 'test:',fetch});const signal=new AbortController().signal,draft={...document,id:'graphic / one'};
  expect((await createLinkImpactService(format).inspect(draft,signal)).ok).toBe(true);
  expect(fetch).toHaveBeenCalledOnce();const [url,init]=fetch.mock.calls[0] as unknown as [string,RequestInit];expect(url).toBe('test:/api/v1/editor/documents/graphic%20%2F%20one/link-impact');expect(init.method).toBe('POST');expect(JSON.parse(init.body as string)).toEqual({draft});expect(init.signal).toBe(signal);
});

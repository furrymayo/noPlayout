// D10 migrates the same adapter regressions to U2's canonical implementation.
import {afterEach,expect,it,vi} from 'vitest';
import type {Document} from '../../shared/designed';
import fixture from '../../../fixtures/designed/contract-example/document.json';
import {createLinkImpactService} from './fields/link-service';
import {wireBodies} from './panels/testing/link-impact-cases';
import {linkImpactTransport} from './model/link-transport';
import {configureApi,resetApi} from '../lib/api';
const document=structuredClone(fixture) as Document;
const response=(value:unknown)=>new Response(JSON.stringify(value),{headers:{'content-type':'application/json'}});
afterEach(()=>resetApi());
it('D11 source-derived body uses E machine facts and canonical U2 break wording without evaluating compatibility',async()=>{
  const request=vi.fn(async()=>response(wireBodies.renamed));
  const signal=new AbortController().signal,result=await createLinkImpactService(request).inspect(document,signal);
  expect(request).toHaveBeenCalledOnce();const [path,init]=request.mock.calls[0]as unknown as[string,RequestInit];expect(path).toBe('/api/v1/editor/documents/contract-example/link-impact');expect(JSON.parse(init.body as string)).toEqual({draft:document});expect(init.signal).toBeInstanceOf(AbortSignal);
  expect(result.ok&&result.value.breaks[0]).toMatchObject({control:'id',reason:'the id changes'});expect(document).toEqual(fixture);
});
it('D11 malformed or cancelled source-derived inspection never becomes empty success',async()=>{
  const use=wireBodies.renamed.uses[0];
  for(const body of [{uses:null,breaks:[]},{showId:null,uses:[],breaks:[{...use,control:'deleted',detail:''}]},{...wireBodies.renamed,breaks:[{...use,control:'unexpected',detail:''}]}]){
    expect((await createLinkImpactService(async()=>response(body)).inspect(document,new AbortController().signal)).ok).toBe(false);
  }
  const abort=new AbortController(),body=response(wireBodies.empty),request=vi.fn(async()=>{abort.abort();return body;});const cancelled=await createLinkImpactService(request).inspect(document,abort.signal);expect(cancelled.ok).toBe(false);expect(cancelled).not.toHaveProperty('value');
});
it('D11 source-derived missing-variable body uses canonical wording, not an internal id',async()=>{
  const result=await createLinkImpactService(async()=>response(wireBodies.links)).inspect(document,new AbortController().signal);
  expect(result.ok&&result.value.uses[1].variableName).toBe('Variable not found');
});
it('D11 source-derived empty body uses exact draft wrapper, encoded path, linked cancellation and no mutation retry',async()=>{
  const fetch=vi.fn(async()=>response(wireBodies.empty));configureApi({origin:()=> 'test:',fetch});const abort=new AbortController(),draft={...document,id:'graphic / one'};
  expect((await createLinkImpactService(linkImpactTransport).inspect(draft,abort.signal)).ok).toBe(true);
  expect(fetch).toHaveBeenCalledOnce();const [url,init]=fetch.mock.calls[0]as unknown as[string,RequestInit];expect(url).toBe('test:/api/v1/editor/documents/graphic%20%2F%20one/link-impact');expect(init.method).toBe('POST');expect(JSON.parse(init.body as string)).toEqual({draft});expect(init.signal).toBeInstanceOf(AbortSignal);
  const pendingFetch=vi.fn((_url:unknown,_init?:RequestInit)=>new Promise<Response>(()=>{}));configureApi({fetch:pendingFetch});const pending=createLinkImpactService(linkImpactTransport).inspect(draft,abort.signal);expect(pendingFetch).toHaveBeenCalledOnce();abort.abort();expect((await pending).ok).toBe(false);expect(pendingFetch.mock.calls[0][1]?.signal?.aborted).toBe(true);
});

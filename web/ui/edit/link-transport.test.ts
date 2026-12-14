import {afterEach,expect,it,vi} from 'vitest';
import {configureApi,resetApi} from '../lib/api';
import {linkImpactTransport} from './model/link-transport';
import {createLinkImpactService} from './fields/link-service';
import {wireBodies} from './panels/testing/link-impact-cases';
import fixture from '../../../fixtures/designed/contract-example/document.json';
import type {Document} from '../../shared/designed';
afterEach(()=>resetApi());
it('D10 configured transport hands U2 the original streaming Response, with no JSON reserialization or retry',async()=>{
  const response=new Response(JSON.stringify(wireBodies.empty),{headers:{'content-type':'application/json'}}),fetch=vi.fn(async()=>response);
  configureApi({origin:()=> 'test:',fetch});const signal=new AbortController().signal;
  const result=await linkImpactTransport('/api/v1/editor/documents/graphic%2Fone/link-impact',{method:'POST',headers:{accept:'application/json','content-type':'application/json'},body:JSON.stringify({draft:{id:'graphic/one'}}),signal});
  expect(result).toBe(response);expect(result.bodyUsed).toBe(false);expect(fetch).toHaveBeenCalledOnce();const[url,init]=fetch.mock.calls[0]as unknown as[string,RequestInit];expect(url).toBe('test:/api/v1/editor/documents/graphic%2Fone/link-impact');expect(init.signal).toBe(signal);expect(JSON.parse(init.body as string)).toEqual({draft:{id:'graphic/one'}});
});
it('D11 source-derived error body survives the shared client into the canonical U2 service',async()=>{
  const fetch=vi.fn(async()=>new Response(JSON.stringify(wireBodies.notFound),{status:404,headers:{'content-type':'application/problem+json'}}));configureApi({origin:()=> 'test:',fetch});
  const result=await createLinkImpactService(linkImpactTransport).inspect(structuredClone(fixture)as Document,new AbortController().signal);
  expect(result).toEqual({ok:false,error:wireBodies.notFound});expect(fetch).toHaveBeenCalledOnce();
});
it('raw transport keeps oversized error bodies bounded and rejects superseded engine answers',async()=>{
  configureApi({origin:()=> 'test:',fetch:vi.fn(async()=>new Response(' '.repeat(4_194_305),{status:422,headers:{'content-type':'application/problem+json'}}))});
  const result=await createLinkImpactService(linkImpactTransport).inspect(structuredClone(fixture)as Document,new AbortController().signal);expect(result.ok).toBe(false);expect(result).not.toHaveProperty('value');
  let generation=0;configureApi({generation:()=>generation,fetch:vi.fn(async()=>{generation++;return new Response(JSON.stringify(wireBodies.empty),{headers:{'content-type':'application/json'}});})});
  expect((await createLinkImpactService(linkImpactTransport).inspect(structuredClone(fixture)as Document,new AbortController().signal)).ok).toBe(false);
});

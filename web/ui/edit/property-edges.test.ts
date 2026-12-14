// @vitest-environment happy-dom
import {flushSync,mount,unmount} from 'svelte';
import {afterEach,expect,it,vi} from 'vitest';
import Properties from './Properties.svelte';
import FontImportDialog from './FontImportDialog.svelte';
import Edit from './Edit.svelte';
import {EditorWorkspace} from './store.svelte';
import type {EditorService} from '../../shared/editor-ui';
import type {Document} from '../../shared/designed';
import example from '../../../fixtures/designed/contract-example/document.json';
const doc=()=>{const d=structuredClone(example) as Document;d.editor={elements:{}};return d;};
let instance:ReturnType<typeof mount>|undefined;
afterEach(()=>{if(instance)unmount(instance);instance=undefined;document.body.innerHTML='';});
const change=(id:string,value:string)=>{const e=document.querySelector(`[data-testid="${id}"]`) as HTMLInputElement;e.value=value;e.dispatchEvent(new Event('change',{bubbles:true}));flushSync();};
it('locked controls cannot change a document through synthetic gradient events',()=>{
  const d=doc();d.editor!.elements.bar={hidden:false,locked:true};const changes=vi.fn();
  instance=mount(Properties,{target:document.body,props:{document:d,elementId:'bar',onDocumentChange:changes,onError:vi.fn()}});flushSync();
  change('fill-kind','solid');expect(changes).not.toHaveBeenCalled();
});
it('clock dedicated value/running references are visible and unbind clears both binding forms',()=>{
  const d=doc(),clock=d.elements.find(e=>e.kind==='clock')!;if(clock.kind!=='clock')throw new Error();
  clock.properties.valueField='elapsed';delete clock.bindings.valueMs;const changes=vi.fn();
  instance=mount(Properties,{target:document.body,props:{document:d,elementId:clock.id,onDocumentChange:changes,onError:vi.fn()}});flushSync();
  expect(document.querySelector('[data-testid="bound-valueMs"]')?.textContent).toContain(d.fields.find(f=>f.id==='elapsed')!.label);
  (document.querySelector('[data-testid="bind-valueMs"]') as HTMLButtonElement).click();flushSync();change('binding-valueMs','');
  const next=changes.mock.calls[0][0] as Document,el=next.elements.find(e=>e.id===clock.id)!;if(el.kind!=='clock')throw new Error();
  expect(el.properties.valueField).toBeUndefined();expect(el.bindings.valueMs).toBeUndefined();
});
it('a forged font file change without licence confirmation does not call upload',()=>{
  const upload=vi.fn();instance=mount(FontImportDialog,{target:document.body,props:{service:{fontUpload:upload}as unknown as EditorService,onImported:vi.fn(),onClose:vi.fn()}});flushSync();
  const input=document.querySelector('[data-testid="import-font-file"]') as HTMLInputElement;
  Object.defineProperty(input,'files',{value:[new File(['x'],'Font.ttf')]});input.dispatchEvent(new Event('change',{bubbles:true}));flushSync();
  // Even a forged click on the confirm handler cannot imply missing consent.
  document.querySelector('[data-testid="import-font-confirm"]')!.dispatchEvent(new MouseEvent('click',{bubbles:true}));flushSync();expect(upload).not.toHaveBeenCalled();
});
it('adding the first image waits for an uploaded declared asset, then creates one undo transaction',async()=>{
  const d=doc();d.assets={};d.elements=d.elements.filter(e=>e.kind!=='image');
  d.fields=d.fields.filter(f=>f.kind!=='image');const assetUpload=vi.fn(async()=>({ok:true as const,value:{hash:'b'.repeat(64),asset:{mediaType:'image/png',extension:'png'}}}));
  const service={libraryList:async()=>({ok:true,value:[]}),fontsList:async()=>({ok:true,value:[]}),documentGet:async()=>({ok:true,value:{id:d.id,revision:1,document:d}}),assetUpload,previewStart:async()=>({ok:false,error:{type:'about:blank',status:503,title:'Unavailable'}})} as unknown as EditorService;
  const editor=new EditorWorkspace(service,()=>1);await editor.select({documentId:d.id,elementIds:[]});
  instance=mount(Edit,{target:document.body,props:{editor}});flushSync();
  (document.querySelector('[data-testid="add-image"]') as HTMLButtonElement).click();flushSync();
  expect(editor.draft?.document.elements.some(e=>e.kind==='image')).toBe(false);
  const input=document.querySelector('[data-testid="add-image-file"]') as HTMLInputElement;expect(input).not.toBeNull();
  Object.defineProperty(input,'files',{value:[new File(['png'],'logo.png',{type:'image/png'})]});input.dispatchEvent(new Event('change',{bubbles:true}));for(let i=0;i<10;i++)await Promise.resolve();flushSync();
  expect(assetUpload).toHaveBeenCalledOnce();expect(editor.draft?.document.elements.at(-1)).toMatchObject({kind:'image',properties:{assetHash:'b'.repeat(64)}});
  expect(editor.draft?.document.assets['b'.repeat(64)]).toEqual({mediaType:'image/png',extension:'png'});editor.undo();expect(editor.draft?.document).toEqual(d);
});
it('unmount aborts a pending editor-only reference read and never fetches it through runtime assets',async()=>{
  const d=doc();d.editor!.referenceImage={hash:'c'.repeat(64),mediaType:'image/png',extension:'png',opacity:0.5};
  const service={libraryList:async()=>({ok:true,value:[]}),fontsList:async()=>({ok:true,value:[]}),documentGet:async()=>({ok:true,value:{id:d.id,revision:1,document:d}}),previewStart:async()=>({ok:false,error:{type:'about:blank',status:503,title:'Unavailable'}})} as unknown as EditorService;
  const editor=new EditorWorkspace(service,()=>1);await editor.select({documentId:d.id,elementIds:[]});
  const download=vi.fn((_hash:string,_signal:AbortSignal)=>new Promise<never>(()=>{}));
  instance=mount(Edit,{target:document.body,props:{editor,referenceResources:{download,upload:vi.fn()}}});flushSync();
  expect(download).toHaveBeenCalledOnce();const signal=download.mock.calls[0][1];expect(signal.aborted).toBe(false);await unmount(instance);instance=undefined;expect(signal.aborted).toBe(true);
});
it('references cannot silently upload through runtime assets when the editor resource adapter is absent',async()=>{
  const d=doc(),assetUpload=vi.fn();const service={libraryList:async()=>({ok:true,value:[]}),fontsList:async()=>({ok:true,value:[]}),documentGet:async()=>({ok:true,value:{id:d.id,revision:1,document:d}}),assetUpload,previewStart:async()=>({ok:false,error:{type:'about:blank',status:503,title:'Unavailable'}})} as unknown as EditorService;
  const editor=new EditorWorkspace(service,()=>1);await editor.select({documentId:d.id,elementIds:[]});
  instance=mount(Edit,{target:document.body,props:{editor}});flushSync();
  expect((document.querySelector('[data-testid="reference-file"]') as HTMLInputElement).disabled).toBe(true);expect(assetUpload).not.toHaveBeenCalled();
});

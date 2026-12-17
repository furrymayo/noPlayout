// @vitest-environment happy-dom
import {afterEach,expect,it,vi} from 'vitest';
import {flushSync,mount,unmount} from 'svelte';
import type {EditorService} from '../../shared/editor-ui';
import type {Document} from '../../shared/designed';
import example from '../../../fixtures/designed/contract-example/document.json';
import Edit from './Edit.svelte';
import {EditorWorkspace} from './store.svelte';
import {configureApi,resetApi} from '../lib/api';
import {wireBodies} from './panels/testing/link-impact-cases';
import {evaluateTransforms} from '../../designed/evaluator';
let instance:ReturnType<typeof mount>|undefined;
const turns=async()=>{for(let i=0;i<20;i++)await Promise.resolve();flushSync();};
afterEach(async()=>{if(instance)await unmount(instance);instance=undefined;document.body.innerHTML='';resetApi();});
async function rig(canonical=false){
  const document=structuredClone(example)as Document;document.editor={elements:{}};
  const save=vi.fn<EditorService['documentSave']>(async c=>({ok:true,value:{id:document.id,revision:3,document:c.body}}));
  const service={documentGet:async()=>({ok:true,value:{id:document.id,revision:2,document}}),documentSave:save,libraryList:async()=>({ok:true,value:[]}),fontsList:async()=>({ok:true,value:[]}),previewStart:async()=>({ok:false,error:{type:'about:blank',status:503,title:'Unavailable'}})}as unknown as EditorService;
  const editor=new EditorWorkspace(service,()=>1);await editor.select({documentId:document.id,elementIds:['title'],fieldId:'headline',segmentId:'in'});
  const inspect=vi.fn(async()=>({ok:true as const,value:{uses:[],breaks:[],showId:null}}));
  instance=mount(Edit,{target:globalThis.document.body,props:{editor,...(canonical?{}:{linkService:{inspect}})}});await turns();return{editor,save,inspect};
}
const input=(id:string,value:string)=>{const node=document.querySelector(`[data-testid="${id}"]`)as HTMLInputElement;expect(node).not.toBeNull();node.value=value;node.dispatchEvent(new Event('input',{bubbles:true}));flushSync();};
it('D10 mounts real panels and saves pending Fields and Timeline edits through their ordered guards in one Save',async()=>{
  const {editor,save,inspect}=await rig();expect(document.querySelector('[data-testid="u2-library"]')).not.toBeNull();expect(document.querySelector('[data-testid="u2-timeline"]')).not.toBeNull();
  input('u2-field-label','New headline label');input('u2-duration','700');await turns();await editor.save();await turns();
  expect(inspect).toHaveBeenCalled();expect(save).toHaveBeenCalledOnce();const submitted=save.mock.calls[0][0].body;expect(submitted.fields.find(f=>f.id==='headline')?.label).toBe('New headline label');expect(submitted.segments[0].durationMs).toBe(700);expect(editor.draft?.dirty).toBe(false);
});
it('D10 the real Timeline cursor drives shared-evaluator canvas geometry with preview unavailable',async()=>{
  const {editor,save}=await rig();editor.selection={...editor.selection,elementIds:['bar']};flushSync();
  const scrub=document.querySelector('[data-testid="u2-scrub"]')as HTMLInputElement;expect(scrub.disabled).toBe(false);input('u2-scrub','250');await turns();
  expect(editor.scrubPoint).toMatchObject({segmentId:'in',timeMs:250});expect(editor.frame).toBeUndefined();expect(save).not.toHaveBeenCalled();
  const geometry=evaluateTransforms(editor.draft!.document,editor.data,'in',250);
  expect(document.querySelector('[data-testid="canvas-selection"]')?.getAttribute('points')).toBe(geometry.bar.world.corners.map(([x,y])=>`${x},${y}`).join(' '));
});
it('D11 source-derived HTTP bodies drive the real W6 dialog: Cancel retains draft, Save anyway publishes once',async()=>{
  configureApi({origin:()=> 'test:',fetch:vi.fn(async(_url,init)=>{const {draft}=JSON.parse(init!.body as string)as{draft:Document};return new Response(JSON.stringify(draft.fields.some(f=>f.id==='headline')?wireBodies.links:wireBodies.renamed),{headers:{'content-type':'application/json'}});})});
  const {editor,save}=await rig(true);input('u2-field-id','newHeadline');await turns();
  const cancelled=editor.save();await turns();expect(document.querySelector('[data-testid="u2-link-save-dialog"]')).not.toBeNull();(document.querySelector('[data-testid="u2-link-save-cancel"]')as HTMLButtonElement).click();await cancelled;await turns();expect(save).not.toHaveBeenCalled();expect(editor.draft?.dirty).toBe(true);
  const approved=editor.save();await turns();expect(document.querySelector('[data-testid="u2-link-save-dialog"]')).not.toBeNull();(document.querySelector('[data-testid="u2-link-save-anyway"]')as HTMLButtonElement).click();await approved;await turns();expect(save).toHaveBeenCalledOnce();expect(save.mock.calls[0][0].body.fields.some(f=>f.id==='newHeadline')).toBe(true);expect(editor.draft?.dirty).toBe(false);
});
it('D10 header Save invokes the real Coded panel guard and flushes pending metadata',async()=>{
  const row={kind:'coded' as const,id:'coded',name:'Coded',revision:2,warnings:[],usedInRundownItems:0};
  const save=vi.fn<EditorService['codedMetadataSave']>(async()=>({ok:true,value:{...row,revision:3}}));
  const service={codedMetadataSave:save,libraryList:async()=>({ok:true,value:[]}),fontsList:async()=>({ok:true,value:[]})}as unknown as EditorService;
  const editor=new EditorWorkspace(service,()=>1);editor.coded={row,metadata:{name:'Coded',defaults:{}},detail:{id:'coded',manifestId:'coded',name:'Coded',current:'a'.repeat(64),manifestUrl:'graphic/manifest.json',versions:[],thumbnails:[],manifest:{id:'coded',name:'Coded'}},editSequence:0,dirty:false};
  instance=mount(Edit,{target:document.body,props:{editor}});await turns();input('u2-coded-name','Updated coded name');await turns();await editor.save();await turns();expect(save).toHaveBeenCalledOnce();expect(save.mock.calls[0][0].body.name).toBe('Updated coded name');expect(editor.coded?.dirty).toBe(false);
  editor.previewFailed=true;flushSync();expect(document.querySelector('.coded-frame')?.textContent).toContain("Preview renderer didn't start.");
});

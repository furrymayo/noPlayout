// @vitest-environment happy-dom
import {afterEach,expect,it,vi} from 'vitest';
import {flushSync,mount,unmount} from 'svelte';
import type {EditorService} from '../../shared/editor-ui';
import type {Document} from '../../shared/designed';
import example from '../../../fixtures/designed/contract-example/document.json';
import Edit from './Edit.svelte';
import FieldsProbe from './testing/FieldsProbe.svelte';
import TransferProbe from './testing/TransferProbe.svelte';
import {EditorWorkspace} from './store.svelte';
import {changeProperty} from './model/draft';
const mounted:ReturnType<typeof mount>[]=[];
const turns=async()=>{for(let i=0;i<15;i++)await Promise.resolve();flushSync();};
afterEach(async()=>{for(const component of mounted.splice(0))await unmount(component);document.body.innerHTML='';});
async function rig(fields=false,dirty=true){
  const document=structuredClone(example) as Document;document.editor={elements:{}};
  const save=vi.fn<EditorService['documentSave']>(async input=>({ok:true,value:{id:input.body.id,document:input.body,revision:3}}));
  const service={documentGet:async()=>({ok:true,value:{id:document.id,document,revision:2}}),documentSave:save,libraryList:async()=>({ok:true,value:[]}),fontsList:async()=>({ok:true,value:[]}),previewStart:async()=>({ok:false,error:{type:'about:blank',title:'Unavailable',status:503}})} as unknown as EditorService;
  const editor=new EditorWorkspace(service,()=>1);await editor.select({documentId:document.id,elementIds:[]});
  if(dirty)editor.change(changeProperty(editor.draft!.document,'bar','x',40),{transactionId:'edit'});
  mounted.push(mount(Edit,{target:globalThis.document.body,props:{editor,components:{ImportExportDialogs:TransferProbe,...(fields?{DataFieldsPane:FieldsProbe}:{})}}}));await turns();
  return {editor,save};
}
it('exposes one ordered Save registrar to Fields by prop and context, including toolbar Save',async()=>{
  const {editor,save}=await rig(true);
  expect(document.querySelector('[data-testid="guard-probe"]')?.textContent).toBe('registered');
  (document.querySelector('[data-testid="edit-save"]') as HTMLButtonElement).click();await turns();
  expect(save).not.toHaveBeenCalled();expect(editor.draft?.dirty).toBe(true);
});
it('passes current dirty/revision to U2 transfer, leaves native absent, and Save first uses the same guards',async()=>{
  const {editor,save}=await rig(true);
  expect(document.querySelector('[data-testid="transfer-context"]')?.textContent).toBe(JSON.stringify({dirty:true,revision:2}));
  expect(document.querySelector('[data-testid="transfer-native"]')?.textContent).toBe('absent');
  const button=document.querySelector('[data-testid="transfer-save-first"]') as HTMLButtonElement;expect(button.disabled).toBe(false);button.click();await turns();
  expect(save).not.toHaveBeenCalled();expect(editor.draft?.dirty).toBe(true);
});
it('updates transfer context only after a successful Save and removes guards when Fields unmounts',async()=>{
  const {editor,save}=await rig();
  (document.querySelector('[data-testid="transfer-save-first"]') as HTMLButtonElement).click();await turns();
  expect(save).toHaveBeenCalledOnce();expect(document.querySelector('[data-testid="transfer-context"]')?.textContent).toBe(JSON.stringify({dirty:false,revision:3}));
  const guarded=await rig(true);await unmount(mounted.pop()!);await guarded.editor.save();expect(guarded.save).toHaveBeenCalledOnce();
});
it('pending field typing makes transfer dirty even before the panel flushes a document transaction',async()=>{
  const {editor}=await rig(true,false);expect(editor.draft?.dirty).toBe(false);
  (document.querySelector('[data-testid="probe-pending-on"]') as HTMLButtonElement).click();await turns();
  expect(editor.draft?.dirty).toBe(false);expect(document.querySelector('[data-testid="transfer-context"]')?.textContent).toBe(JSON.stringify({dirty:true,revision:2}));
  (document.querySelector('[data-testid="probe-pending-off"]') as HTMLButtonElement).click();await turns();
  expect(document.querySelector('[data-testid="transfer-context"]')?.textContent).toBe(JSON.stringify({dirty:false,revision:2}));
});

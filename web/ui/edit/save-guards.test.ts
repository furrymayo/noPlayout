// @vitest-environment happy-dom
import {describe,expect,it,vi} from 'vitest';
import {EditorWorkspace} from './store.svelte';
import type {EditorService} from '../../shared/editor-ui';
import type {Document} from '../../shared/designed';
import example from '../../../fixtures/designed/contract-example/document.json';
import {changeProperty} from './model/draft';
import type {SaveGuard} from './composition';
async function rig(){
  const document=structuredClone(example) as Document;document.editor={elements:{}};
  const save=vi.fn<EditorService['documentSave']>(async input=>({ok:true,value:{id:input.body.id,document:input.body,revision:3}}));
  const service={documentGet:async()=>({ok:true,value:{id:document.id,document,revision:2}}),documentSave:save,libraryList:async()=>({ok:true,value:[]}),fontsList:async()=>({ok:true,value:[]})} as unknown as EditorService;
  const workspace=new EditorWorkspace(service,()=>1);await workspace.select({documentId:document.id,elementIds:[]});
  workspace.change(changeProperty(workspace.draft!.document,'bar','x',40),{transactionId:'edit'});
  return {workspace,save};
}
describe('D2 ordered shell Save guards',()=>{
  it('awaits guards in registration order before publishing the exact inspected draft',async()=>{
    const {workspace:w,save}=await rig(),order:string[]=[];let allow!:(value:boolean)=>void;
    w.registerSaveGuard(()=>new Promise(resolve=>{order.push('first');allow=resolve;}));
    w.registerSaveGuard(async()=>{order.push('second');return true;});
    const pending=w.save();expect(order).toEqual(['first']);expect(save).not.toHaveBeenCalled();expect(w.saving).toBe(true);
    allow(true);await pending;expect(order).toEqual(['first','second']);expect(save).toHaveBeenCalledOnce();expect(w.draft?.dirty).toBe(false);
  });
  it('false cancels Save, retains the dirty draft and does not invoke later guards',async()=>{
    const {workspace:w,save}=await rig(),later=vi.fn(async()=>true),before=w.draft;
    w.registerSaveGuard(async()=>false);w.registerSaveGuard(later);await w.save();
    expect(save).not.toHaveBeenCalled();expect(later).not.toHaveBeenCalled();expect(w.draft).toBe(before);expect(w.draft?.dirty).toBe(true);expect(w.saving).toBe(false);
  });
  it('unregisters precisely one registration, even if the same callback was registered twice',async()=>{
    const {workspace:w,save}=await rig(),guard=vi.fn(async()=>true);
    const unregister=w.registerSaveGuard(guard);w.registerSaveGuard(guard);unregister();unregister();await w.save();
    expect(guard).toHaveBeenCalledOnce();expect(save).toHaveBeenCalledOnce();
  });
  it('does not save a different draft edited while a confirm was pending',async()=>{
    const {workspace:w,save}=await rig();let allow!:(value:boolean)=>void;
    w.registerSaveGuard(()=>new Promise(resolve=>allow=resolve));const pending=w.save();
    w.change(changeProperty(w.draft!.document,'bar','x',88),{transactionId:'newer'});allow(true);await pending;
    expect(save).not.toHaveBeenCalled();expect(w.draft?.document.elements.find(e=>e.id==='bar')?.transform.x).toBe(88);expect(w.draft?.dirty).toBe(true);
  });
  it('a throwing guard fails closed with plain error wording, no raw exception or publication',async()=>{
    const {workspace:w,save}=await rig();w.registerSaveGuard(async()=>{throw new Error('private raw diagnostics');});await w.save();
    expect(save).not.toHaveBeenCalled();expect(w.problem?.title).not.toContain('private raw');expect(w.problem).toBeDefined();expect(w.saving).toBe(false);
  });
  it('requires an explicit true result, not a truthy value from an invalid adapter',async()=>{
    const {workspace:w,save}=await rig();w.registerSaveGuard((async()=>'yes') as unknown as SaveGuard);await w.save();expect(save).not.toHaveBeenCalled();
  });
  it('cancels a confirm spanning an epoch or registration change, and permits a later fresh Save',async()=>{
    const {workspace:w,save}=await rig();let allow!:(value:boolean)=>void;
    const unregister=w.registerSaveGuard(()=>new Promise(resolve=>allow=resolve));const pending=w.save();unregister();allow(true);await pending;
    expect(save).not.toHaveBeenCalled();expect(w.draft?.dirty).toBe(true);await w.save();expect(save).toHaveBeenCalledOnce();
    const other=await rig();let approve!:(value:boolean)=>void;other.workspace.registerSaveGuard(()=>new Promise(resolve=>approve=resolve));const saving=other.workspace.save();other.workspace.retireEpoch();approve(true);await saving;expect(other.save).not.toHaveBeenCalled();
  });
  it('does not run concurrent confirms when Save is clicked twice',async()=>{
    const {workspace:w,save}=await rig();let allow!:(value:boolean)=>void;
    const guard=vi.fn(()=>new Promise<boolean>(resolve=>allow=resolve));w.registerSaveGuard(guard);const pending=w.save();await w.save();expect(guard).toHaveBeenCalledOnce();allow(true);await pending;expect(save).toHaveBeenCalledOnce();
  });
  it('takes its Save snapshot after U2 synchronously flushes valid field text, before inspecting it',async()=>{
    const {workspace:w,save}=await rig();w.registerSaveGuard(async()=>{
      w.change(changeProperty(w.draft!.document,'bar','x',99),{transactionId:'panel-flush'});
      await Promise.resolve();return true;
    });await w.save();
    expect(save).toHaveBeenCalledOnce();expect(save.mock.calls[0][0].body.elements.find(e=>e.id==='bar')?.transform.x).toBe(99);expect(w.draft?.dirty).toBe(false);
  });
  it('panel async flushes cannot overwrite or publish an operator edit made while the guard waited',async()=>{
    const {workspace:w,save}=await rig();let allow!:()=>void;
    w.registerPanelSaveGuard('timeline',async()=>{await new Promise<void>(resolve=>allow=resolve);w.change(changeProperty(w.draft!.document,'bar','x',55),{transactionId:'panel'},'timeline');return true;});
    const pending=w.save();w.change(changeProperty(w.draft!.document,'bar','x',88),{transactionId:'operator'});allow();await pending;
    expect(save).not.toHaveBeenCalled();expect(w.draft?.document.elements.find(e=>e.id==='bar')?.transform.x).toBe(88);expect(w.draft?.dirty).toBe(true);
  });
  it('a later Timeline guard may not change the fields approved by the Fields link guard',async()=>{
    const {workspace:w,save}=await rig();w.registerPanelSaveGuard('fields',async()=>true);
    w.registerPanelSaveGuard('timeline',async()=>{await Promise.resolve();const next=structuredClone(w.draft!.document);next.fields[0].label='Unexpected field change';w.change(next,{transactionId:'wrong-owner'},'timeline');return true;});await w.save();expect(save).not.toHaveBeenCalled();expect(w.draft?.dirty).toBe(true);
  });
});

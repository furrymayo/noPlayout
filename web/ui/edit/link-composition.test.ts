// @vitest-environment happy-dom
import {afterEach,expect,it,vi} from 'vitest';
import {flushSync,mount,unmount} from 'svelte';
import type {EditorService} from '../../shared/editor-ui';
import type {Document} from '../../shared/designed';
import example from '../../../fixtures/designed/contract-example/document.json';
import type {LinkImpactService} from './fields/links';
import {createLinkImpactService} from './fields/link-service';
import {changeProperty} from './model/draft';
import Edit from './Edit.svelte';
import LinkProbe from './testing/LinkProbe.svelte';
import {EditorWorkspace} from './store.svelte';
import {configureApi,resetApi} from '../lib/api';
const turns=async()=>{for(let i=0;i<20;i++)await Promise.resolve();flushSync();};
let instance:ReturnType<typeof mount>|undefined;
afterEach(async()=>{if(instance)await unmount(instance);instance=undefined;document.body.innerHTML='';resetApi();});
async function rig(linkService?:LinkImpactService,createService?:typeof createLinkImpactService){
  const document=structuredClone(example) as Document;document.editor={elements:{}};
  const save=vi.fn<EditorService['documentSave']>(async c=>({ok:true,value:{id:document.id,revision:3,document:c.body}}));
  const service={documentGet:async()=>({ok:true,value:{id:document.id,revision:2,document}}),documentSave:save,fontsList:async()=>({ok:true,value:[]}),libraryList:async()=>({ok:true,value:[]}),previewStart:async()=>({ok:false,error:{type:'about:blank',title:'Unavailable',status:503}})} as unknown as EditorService;
  const editor=new EditorWorkspace(service,()=>1);await editor.select({documentId:document.id,elementIds:[]});editor.change(changeProperty(editor.draft!.document,'bar','x',44),{transactionId:'edit'});
  instance=mount(Edit,{target:globalThis.document.body,props:{editor,linkService,components:{DataFieldsPane:LinkProbe,...(createService?{createLinkImpactService:createService}:{})}}});await turns();return{editor,save};
}
it('forwards the supplied typed link service to Fields and guarded Save, then aborts it on teardown',async()=>{
  const inspect=vi.fn<LinkImpactService['inspect']>(async()=>({ok:true,value:{uses:[],breaks:[]}})),{save}=await rig({inspect});
  expect(document.querySelector('[data-testid="link-probe"]')?.textContent).toBe('supplied');(document.querySelector('[data-testid="edit-save"]') as HTMLButtonElement).click();await turns();expect(inspect).toHaveBeenCalledOnce();expect(save).toHaveBeenCalledOnce();
  const signal=inspect.mock.calls[0][1];expect(signal.aborted).toBe(false);await unmount(instance!);instance=undefined;expect(signal.aborted).toBe(true);
});
it('D11 source-derived empty body composes configured transport through the canonical U2 factory',async()=>{
  configureApi({origin:()=> 'test:',fetch:vi.fn(async()=>new Response(JSON.stringify({showId:null,uses:[],breaks:[]}),{headers:{'content-type':'application/json'}}))});
  const factory=vi.fn(createLinkImpactService),{save}=await rig(undefined,factory);
  (document.querySelector('[data-testid="edit-save"]') as HTMLButtonElement).click();await turns();expect(factory).toHaveBeenCalledOnce();expect(save).toHaveBeenCalledOnce();
});
it('failed inspection cancels publication and keeps the dirty draft, never assumes no links',async()=>{
  const {editor,save}=await rig({inspect:async()=>({ok:false,error:{type:'about:blank',title:'Test refusal',status:503}})});
  (document.querySelector('[data-testid="edit-save"]') as HTMLButtonElement).click();await turns();expect(save).not.toHaveBeenCalled();expect(editor.draft?.dirty).toBe(true);
});

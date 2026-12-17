// @vitest-environment happy-dom
import {flushSync,mount,unmount} from 'svelte';
import {afterEach,expect,it,vi} from 'vitest';
import type {Document} from '../../shared/designed';
import type {ExportState} from '../../shared/editor-api';
import type {EditorService} from '../../shared/editor-ui';
import type {NativeEditorService} from './panels/interfaces';
import example from '../../../fixtures/designed/contract-example/document.json';
import Edit from './Edit.svelte';
import editSource from './Edit.svelte?raw';
import Transfer from './panels/ImportExportDialogs.svelte';
import * as nativeBridge from './transfer/native';
import {EditorWorkspace} from './store.svelte';

const mounts:ReturnType<typeof mount>[]=[];
const finishes:Array<()=>void>=[];
const styles:HTMLStyleElement[]=[];
const turns=async()=>{for(let i=0;i<30;i++)await Promise.resolve();flushSync();};
const find=(id:string)=>document.querySelector(`[data-testid="${id}"]`)as HTMLButtonElement;
const click=(id:string)=>{expect(find(id),id).not.toBeNull();find(id).click();flushSync();};
const cases=[{phase:'choosing',nativePhase:'choosing',text:'Waiting for you to choose a folder…'},{phase:'saving',nativePhase:'writing',text:'Saving…'}]as const;
const pass={manifestValid:'pass',noExternalDependencies:'pass',thumbnailRendered:'pass',fontEmbedding:'pass'}as const;
const job=(requestId:string):ExportState=>({jobId:'mock-job',documentId:example.id,documentRevision:4,requestId,checklist:pass,issues:[],artifact:{artifactId:'mock-artifact',hash:'a'.repeat(64),byteLength:3,mediaType:'application/zip',downloadUrl:'/api/v1/editor/artifacts/mock-artifact'}});

function applyEditStyles(){
  // Vitest's DOM lane does not inject compiled Svelte CSS. Use the real Edit
  // stylesheet, including its ancestor hide rule, not a test-only approximation.
  const source=editSource.match(/<style>([\s\S]*?)<\/style>/)?.[1];
  expect(source).toBeDefined();
  const style=document.createElement('style');
  style.textContent=source!.replace(/:global\(([^)]+)\)/g,'$1');
  document.head.append(style);styles.push(style);
}
function visibleThroughAncestors(element:HTMLElement){
  if(!element.isConnected)return false;
  for(let node:HTMLElement|null=element;node;node=node.parentElement){
    const css=getComputedStyle(node);
    if(css.display==='none'||css.visibility==='hidden'||css.visibility==='collapse')return false;
  }
  return true;
}
function heldNative(){
  let phase:((phase:'choosing'|'writing')=>void)|undefined;
  const native:NativeEditorService={available:true,folderExportAvailable:true,reveal:vi.fn(),materialize:vi.fn<NativeEditorService['materialize']>((_intent,_signal,onPhase)=>{
    phase=onPhase;phase?.('choosing');
    return new Promise(resolve=>finishes.push(()=>resolve({ok:true,value:undefined})));
  })};
  vi.spyOn(nativeBridge,'createNativeEditorService').mockReturnValue(native);
  return{native,setPhase:(next:'choosing'|'writing')=>{phase?.(next);flushSync();}};
}
function announcedStatus(text:string){
  const statuses=[...document.querySelectorAll<HTMLElement>('[role="status"]')].filter(node=>node.textContent===text);
  expect(statuses).toHaveLength(1);
  const status=statuses[0];
  expect(visibleThroughAncestors(status),'caption must not have a display:none ancestor').toBe(true);
  expect(status.getAttribute('role')).toBe('status');
  // role=status is implicitly polite; explicit aria-live must not override that.
  expect(status.getAttribute('aria-live')??'polite').toBe('polite');
  return status;
}
afterEach(async()=>{
  for(const finish of finishes.splice(0))finish();await turns();
  for(const instance of mounts.splice(0))await unmount(instance);
  for(const style of styles.splice(0))style.remove();
  document.body.innerHTML='';vi.restoreAllMocks();
});

it.each(cases)('Edit exposes and politely announces the native $phase caption outside hidden transfer buttons',async({nativePhase,text})=>{
  applyEditStyles();const held=heldNative();
  const doc=structuredClone(example)as Document;doc.editor={elements:{}};
  const service={libraryList:async()=>({ok:true,value:[]}),fontsList:async()=>({ok:true,value:[]}),documentGet:async()=>({ok:true,value:{id:doc.id,document:doc,revision:4}}),previewStart:async()=>({ok:false,error:{type:'about:blank',status:503,title:'Mock preview unavailable'}}),exportPrepare:async({body}:Parameters<EditorService['exportPrepare']>[0])=>({ok:true,value:job(body.requestId)})}as unknown as EditorService;
  const editor=new EditorWorkspace(service,()=>1);await editor.select({documentId:doc.id,elementIds:[]});
  mounts.push(mount(Edit,{target:document.body,props:{editor,components:{ImportExportDialogs:Transfer}}}));await turns();
  click('edit-export');await turns();click('u2-export-folder');click('u2-export-prepare');await turns();click('u2-export-download');await turns();held.setPhase(nativePhase);
  expect(held.native.materialize).toHaveBeenCalledOnce();
  expect(getComputedStyle(document.querySelector('.transfer-dialogs .transfer-buttons')!).display).toBe('none');
  const status=announcedStatus(text);
  expect(status.closest('.transfer-buttons')).toBeNull();
  expect(status.closest('[data-testid="u2-export-dialog"]')).not.toBeNull();
  expect(find('u2-export-cancel').disabled).toBe(true);
});

it('non-Edit transfer keeps one announced caption beside its visible buttons across choosing and saving, then clears it',async()=>{
  applyEditStyles();const held=heldNative();
  mounts.push(mount(Transfer,{target:document.body,props:{service:{exportPrepare:async({body}:Parameters<EditorService['exportPrepare']>[0])=>({ok:true,value:job(body.requestId)})}as unknown as EditorService,selection:{documentId:example.id,elementIds:[]},issues:[],onLibraryChange:vi.fn(),onSelectionChange:vi.fn(),exportContext:{dirty:false,revision:4},exportState:job('mock-request')}}));flushSync();
  click('u2-export-folder');click('u2-export-prepare');await turns();click('u2-export-download');await turns();
  for(const {nativePhase,text}of cases){held.setPhase(nativePhase);const status=announcedStatus(text);expect(status.closest('[data-testid="u2-transfer-controls"]')).not.toBeNull();expect(status.closest('[role="dialog"]')).toBeNull();}
  expect(held.native.materialize).toHaveBeenCalledOnce();
  finishes.splice(0).forEach(finish=>finish());await turns();
  expect(document.querySelector('[role="status"]')).toBeNull();expect(find('u2-export-download').disabled).toBe(false);
});

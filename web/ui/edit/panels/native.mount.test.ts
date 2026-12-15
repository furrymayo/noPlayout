// @vitest-environment happy-dom
// PROPOSAL branch only. Mocked IPC/A0 services, never an actual native dialog.
import {flushSync,mount,unmount} from 'svelte';
import {afterEach,describe,expect,it,vi} from 'vitest';
import {invoke} from '@tauri-apps/api/core';
import {createNativeEditorService} from '../transfer/native';
import type {EditorService} from '../../../shared/editor-ui';
import type {ExportState,LibraryRow} from '../../../shared/editor-api';
import {editorRoutes} from '../../../shared/editor-api';
import example from '../../../../fixtures/designed/contract-example/document.json';
import Library from './LibraryPane.svelte';
import Transfer from './ImportExportDialogs.svelte';
vi.mock('@tauri-apps/api/core',()=>({invoke:vi.fn()}));
vi.mock('@tauri-apps/api/event',()=>({listen:vi.fn(async()=>()=>{})}));
const instances:ReturnType<typeof mount>[]=[];
const native=()=>{Object.defineProperty(window,'__TAURI_INTERNALS__',{configurable:true,value:{}});vi.spyOn(navigator,'platform','get').mockReturnValue('MacIntel');};
const signal=()=>new AbortController().signal;
const find=(id:string)=>document.querySelector(`[data-testid="${id}"]`)as HTMLInputElement;
const click=(id:string)=>{find(id).click();flushSync();};
const id=`library-${'a'.repeat(64)}`,row:LibraryRow={id:'local',kind:'coded',name:'Graphic',revision:4,warnings:[],usedInRundownItems:0};
const pass={manifestValid:'pass',noExternalDependencies:'pass',thumbnailRendered:'pass',fontEmbedding:'pass'}as const;
const job:ExportState={jobId:'job',graphicId:'local',graphicRevision:4,requestId:'request',checklist:pass,issues:[],artifact:{artifactId:'prepared',hash:'b'.repeat(64),byteLength:3,mediaType:'application/zip',downloadUrl:'/api/v1/editor/artifacts/prepared'}};
const service=(overrides:Partial<EditorService>={})=>new Proxy({exportPrepare:async({params,body}:Parameters<EditorService['exportPrepare']>[0])=>({ok:true,value:{jobId:job.jobId,documentId:params.id,documentRevision:body.documentRevision,requestId:body.requestId,checklist:pass,issues:[],artifact:job.artifact}}),codedExportPrepare:async({body}:Parameters<EditorService['codedExportPrepare']>[0])=>({ok:true,value:{...job,requestId:body.requestId}}),...overrides},{get:(t,k)=>t[k as keyof EditorService]??vi.fn(async()=>({ok:false,error:{type:'about:blank',status:404,title:'fixture unavailable'}}))})as EditorService;
const recheck=async()=>{click('u2-export-prepare');for(let i=0;i<30;i++)await Promise.resolve();flushSync();expect(find('u2-export-download').disabled).toBe(false);};
const props=(svc:EditorService)=>({service:svc,selection:{elementIds:[],libraryGraphicId:'local'},onSelectionChange:vi.fn(),onLibraryChange:vi.fn(),issues:[],exportContext:{dirty:false,revision:4},exportState:job});
afterEach(async()=>{for(const instance of instances.splice(0))await unmount(instance);document.body.innerHTML='';delete(window as unknown as Record<string,unknown>).__TAURI_INTERNALS__;vi.restoreAllMocks();vi.mocked(invoke).mockReset();});
describe('PROPOSED app-only native editor transfer',()=>{
 it('is absent in a browser; Reveal/folder stay disabled and browser ZIP download remains',async()=>{
  expect(createNativeEditorService()).toBeUndefined();
  instances.push(mount(Library,{target:document.body,props:{rows:[row],service:service(),selection:{elementIds:[]},onSelectionChange:vi.fn()}}));flushSync();expect(find('u2-library-reveal-local').disabled).toBe(true);await unmount(instances.pop()!);document.body.innerHTML='';
  const download=vi.fn(async()=>({ok:true as const,value:new Blob(['zip'],{type:'application/zip'})}));const create=vi.spyOn(URL,'createObjectURL').mockReturnValue('blob:native-browser-fixture');
  instances.push(mount(Transfer,{target:document.body,props:props(service({artifactDownload:download}))}));flushSync();expect(find('u2-export-folder').disabled).toBe(true);click('u2-export-download');await vi.waitFor(()=>expect(create).toHaveBeenCalledOnce());expect(download).toHaveBeenCalledOnce();expect(invoke).not.toHaveBeenCalled();
 });
 it('passes only the opaque location resource id to the shell, never a JS path',async()=>{
  native();vi.mocked(invoke).mockResolvedValue(null);const location=vi.fn(async()=>({ok:true as const,value:{resourceId:id}}));
  expect(editorRoutes.libraryLocation).toMatchObject({method:'GET',path:'/api/v1/editor/library/{id}/location'});
  instances.push(mount(Library,{target:document.body,props:{rows:[row],service:service({libraryLocation:location}),selection:{elementIds:[]},onSelectionChange:vi.fn()}}));flushSync();expect(find('u2-library-reveal-local').disabled).toBe(false);click('u2-library-reveal-local');await vi.waitFor(()=>expect(invoke).toHaveBeenCalledOnce());expect(location).toHaveBeenCalledWith(expect.objectContaining({params:{id:'local'}}));expect(invoke).toHaveBeenCalledWith('reveal_editor_resource',{resourceId:id});
 });
 it.each([[true,false],[true,true],[false,false],[false,true]]as const)('uses the exact prepared artifact and native filename/mode zip=%s Designed=%s',async(zip,designed)=>{
  native();vi.mocked(invoke).mockResolvedValue('written');const download=vi.fn(),p=props(service({artifactDownload:download}));
  const state:ExportState=designed?{jobId:'job',documentId:example.id,documentRevision:4,requestId:'request',checklist:pass,issues:[],artifact:job.artifact}:job;
  instances.push(mount(Transfer,{target:document.body,props:{...p,selection:{...p.selection,...(designed?{documentId:example.id}:{})},exportState:state}}));flushSync();expect(find('u2-export-folder').disabled).toBe(false);
  const name=find('u2-export-name');name.value='Score bug';name.dispatchEvent(new Event('input',{bubbles:true}));flushSync();if(!zip)click('u2-export-folder');await recheck();click('u2-export-download');await vi.waitFor(()=>expect(invoke).toHaveBeenCalledOnce());expect(invoke).toHaveBeenCalledWith('export_to_folder',{artifactId:'prepared',fileName:'Score bug',zip,byteLength:3,requestId:expect.any(String)});expect(download).not.toHaveBeenCalled();
 });
 it('native Cancel leaves the dialog, filename and prepared artifact unchanged',async()=>{
  native();vi.mocked(invoke).mockResolvedValue('cancelled');const p=props(service());instances.push(mount(Transfer,{target:document.body,props:p}));flushSync();click('u2-export-folder');await recheck();click('u2-export-download');await vi.waitFor(()=>{expect(invoke).toHaveBeenCalledOnce();expect(find('u2-export-download').disabled).toBe(false);});expect(find('u2-export-dialog')).not.toBeNull();expect(find('u2-export-name').value).toBe('graphic');expect(document.querySelector('[role="alert"]')).toBeNull();expect(p.exportState).toBe(job);
 });
 it('renders only the expected existing basename, not raw native errors or destination paths',async()=>{
  native();vi.mocked(invoke).mockRejectedValue({code:'exists',target:'graphic'});instances.push(mount(Transfer,{target:document.body,props:props(service())}));flushSync();click('u2-export-folder');await recheck();click('u2-export-download');await vi.waitFor(()=>expect(document.querySelector('[role="alert"]')?.textContent).toContain('graphic'));expect(document.querySelector('[role="alert"]')?.textContent).toContain('already exists');
  vi.mocked(invoke).mockRejectedValue({code:'write',target:'private-destination-fixture',message:'raw diagnostic'});click('u2-export-download');await vi.waitFor(()=>expect(document.querySelector('[role="alert"]')?.textContent).toContain("couldn't be saved"));expect(document.body.textContent).not.toContain('private-destination-fixture');expect(document.body.textContent).not.toContain('raw diagnostic');
 });
 it('rejects unsafe resource ids and pre-aborted work without invoking any command',async()=>{
  native();const bridge=createNativeEditorService()!;const cancelled=new AbortController();cancelled.abort();expect((await bridge.materialize({artifactId:'prepared',fileName:'graphic',zip:false,byteLength:3},cancelled.signal)).ok).toBe(false);
  for(const resourceId of ['../escape','library/version','opaque/path',id.toUpperCase()])expect((await bridge.reveal({resourceId},signal())).ok).toBe(false);expect(invoke).not.toHaveBeenCalled();
 });
 it('does not accept an unknown IPC result as a successful export',async()=>{
  native();vi.mocked(invoke).mockResolvedValue(undefined);expect((await createNativeEditorService()!.materialize({artifactId:'prepared',fileName:'graphic',zip:true,byteLength:3},signal())).ok).toBe(false);
 });
});

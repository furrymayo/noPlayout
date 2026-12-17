// @vitest-environment happy-dom
import {flushSync,mount,unmount} from 'svelte';
import {afterEach,expect,it,vi} from 'vitest';
import {invoke} from '@tauri-apps/api/core';
import {createNativeEditorService} from '../transfer/native';
import type {EditorService} from '../../../shared/editor-ui';
import type {ExportState} from '../../../shared/editor-api';
import Transfer from './ImportExportDialogs.svelte';
vi.mock('@tauri-apps/api/core',()=>({invoke:vi.fn()}));
vi.mock('@tauri-apps/api/event',()=>({listen:vi.fn(async()=>()=>{})}));
const mounts:ReturnType<typeof mount>[]=[];
const state:ExportState={jobId:'job',graphicId:'local',graphicRevision:4,requestId:'request',checklist:{manifestValid:'pass',noExternalDependencies:'pass',thumbnailRendered:'pass',fontEmbedding:'pass'},issues:[],artifact:{artifactId:'prepared',hash:'a'.repeat(64),byteLength:3,mediaType:'application/zip',downloadUrl:'/api/v1/editor/artifacts/prepared'}};
const find=(id:string)=>document.querySelector(`[data-testid="${id}"]`)as HTMLInputElement;
function desktop(platform='MacIntel'){
 Object.defineProperty(window,'__TAURI_INTERNALS__',{configurable:true,value:{}});vi.spyOn(navigator,'platform','get').mockReturnValue(platform);
 const service=new Proxy({},{get:(_target,key)=>key==='codedExportPrepare'?async({body}:Parameters<EditorService['codedExportPrepare']>[0])=>({ok:true,value:{...state,requestId:body.requestId}}):vi.fn(async()=>({ok:false,error:{type:'about:blank',status:404,title:'fixture'}}))})as EditorService;
 mounts.push(mount(Transfer,{target:document.body,props:{service,selection:{elementIds:[],libraryGraphicId:'local'},onSelectionChange:vi.fn(),onLibraryChange:vi.fn(),issues:[],exportContext:{dirty:false,revision:4},exportState:state}}));flushSync();
}
async function saveFolder(){find('u2-export-folder').click();flushSync();find('u2-export-prepare').click();for(let i=0;i<30;i++)await Promise.resolve();flushSync();find('u2-export-download').click();flushSync();}
afterEach(async()=>{for(const instance of mounts.splice(0))await unmount(instance);document.body.innerHTML='';delete(window as unknown as Record<string,unknown>).__TAURI_INTERNALS__;vi.restoreAllMocks();vi.mocked(invoke).mockReset();});
it('D16 enables Windows folder export through the existing native service and control',()=>{desktop('Win32');expect(createNativeEditorService()?.folderExportAvailable).toBe(true);expect(find('u2-export-folder').disabled).toBe(false);});
it('D16 still disables Linux folder export without disabling desktop Reveal',()=>{desktop('Linux x86_64');expect(createNativeEditorService()?.available).toBe(true);expect(createNativeEditorService()?.folderExportAvailable).toBe(false);expect(find('u2-export-folder').disabled).toBe(true);});
it.each(['pickerUnavailable','pickerFailed'])('D16 %s ends Choosing with a named loud picker failure',async code=>{desktop();vi.mocked(invoke).mockRejectedValue({code,stage:'show',platformCode:-2147467259});await saveFolder();await vi.waitFor(()=>expect(document.querySelector('[role="alert"]')).not.toBeNull());expect(document.querySelector('[role="alert"]')!.textContent).toContain('folder picker');expect(document.querySelector('[role="status"]')).toBeNull();expect(find('u2-export-download').disabled).toBe(false);});
it.each([['MacIntel','cancelled'],['MacIntel','dismissed'],['Win32','cancelled'],['Win32','dismissed']])('D16 %s %s returns idle without an alert',async(platform,outcome)=>{desktop(platform);vi.mocked(invoke).mockResolvedValue(outcome);await saveFolder();await vi.waitFor(()=>expect(invoke).toHaveBeenCalledOnce());await vi.waitFor(()=>expect(find('u2-export-download').disabled).toBe(false));expect(document.querySelector('[role="alert"]')).toBeNull();expect(document.querySelector('[role="status"]')).toBeNull();expect(document.querySelector('[data-testid="u2-export-dialog"]')).not.toBeNull();});

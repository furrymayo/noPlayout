// @vitest-environment happy-dom
// Canvas/decoder doubles below are unit fixtures, never real rendered-media evidence.
import {afterEach,beforeEach,expect,it,vi} from 'vitest';
import {flushSync,mount,unmount} from 'svelte';
import type {Document} from '../../shared/designed';
import type {EditorService} from '../../shared/editor-ui';
import example from '../../../fixtures/designed/contract-example/document.json';
import Edit from './Edit.svelte';
import Toolbar from './Toolbar.svelte';
import {EditorWorkspace} from './store.svelte';
import {createEditorService} from './api';
import {configureApi,resetApi} from '../lib/api';
const turns=async()=>{for(let i=0;i<30;i++)await Promise.resolve();flushSync();};
let instance:ReturnType<typeof mount>|undefined;
let draw:ReturnType<typeof vi.fn>;
beforeEach(()=>{
 draw=vi.fn();vi.spyOn(HTMLCanvasElement.prototype,'getContext').mockReturnValue({drawImage:draw}as unknown as CanvasRenderingContext2D);
 vi.spyOn(HTMLCanvasElement.prototype,'toBlob').mockImplementation((callback,type)=>queueMicrotask(()=>callback(new Blob(['unit PNG fixture'],{type}))));
 vi.spyOn(URL,'createObjectURL').mockReturnValue('blob:reference-unit-fixture');vi.spyOn(URL,'revokeObjectURL').mockImplementation(()=>{});
 vi.spyOn(HTMLMediaElement.prototype,'pause').mockImplementation(()=>{});vi.spyOn(HTMLMediaElement.prototype,'load').mockImplementation(()=>{});
 vi.stubGlobal('Image',class{naturalWidth=2;naturalHeight=3;onload:(()=>void)|null=null;onerror:(()=>void)|null=null;set src(value:string){if(value)queueMicrotask(()=>this.onload?.());}});
});
afterEach(async()=>{if(instance)await unmount(instance);instance=undefined;document.body.innerHTML='';resetApi();vi.restoreAllMocks();vi.unstubAllGlobals();});
function choose(id:string,file:File){const input=document.querySelector(`[data-testid="${id}"]`)as HTMLInputElement;Object.defineProperty(input,'files',{configurable:true,value:[file]});input.dispatchEvent(new Event('change',{bubbles:true}));flushSync();}
async function rig(missing=false){
 const document=structuredClone(example)as Document;document.editor={elements:{},...(missing?{referenceImage:{hash:'c'.repeat(64),mediaType:'image/png' as const,extension:'png' as const,opacity:0.5}}:{})};
 const referenceUpload=vi.fn(async()=>({ok:true as const,value:{hash:'d'.repeat(64),asset:{mediaType:'image/png',extension:'png'}}}));
 const referenceDownload=vi.fn(async()=>({ok:false as const,error:{type:'about:blank',status:404,title:'Missing unit fixture'}}));const assetUpload=vi.fn();
 const service={referenceUpload,referenceDownload,assetUpload,documentGet:async()=>({ok:true,value:{id:document.id,revision:1,document}}),libraryList:async()=>({ok:true,value:[]}),fontsList:async()=>({ok:true,value:[]}),previewStart:async()=>({ok:false,error:{type:'about:blank',status:503,title:'Unavailable'}})}as unknown as EditorService;
 const editor=new EditorWorkspace(service,()=>1);await editor.select({documentId:document.id,elementIds:['title']});instance=mount(Edit,{target:globalThis.document.body,props:{editor}});await turns();return{editor,referenceUpload,referenceDownload,assetUpload};
}
it.each(['image/jpeg','image/webp','image/png'])('R4 %s reference is converted with canvas image/png before the private upload route',async type=>{
 const {editor,referenceUpload,assetUpload}=await rig();choose('reference-file',new File(['unit source image'],'source.image',{type}));await turns();
 expect(HTMLCanvasElement.prototype.toBlob).toHaveBeenCalledWith(expect.any(Function),'image/png');expect(referenceUpload).toHaveBeenCalledOnce();
 const file=(referenceUpload.mock.calls[0] as unknown as [{body:{file:File}}])[0].body.file;expect(file.type).toBe('image/png');expect(file.name).toBe('reference.png');expect(assetUpload).not.toHaveBeenCalled();
 expect(editor.draft?.document.editor?.referenceImage).toMatchObject({hash:'d'.repeat(64),mediaType:'image/png',extension:'png',opacity:0.5});
});
it('R4 an evicted reference 404 shows choose-again state, preserves metadata, and selecting a replacement clears it',async()=>{
 const {editor,referenceDownload,referenceUpload}=await rig(true);expect(referenceDownload).toHaveBeenCalledOnce();
 expect(document.querySelector('[data-testid="reference-missing"]')?.textContent).toContain('This reference image is no longer stored. noPlayout clears older references to make room. Choose it again.');expect(editor.draft?.dirty).toBe(false);expect(editor.draft?.document.editor?.referenceImage?.hash).toBe('c'.repeat(64));
 expect((document.querySelector('[data-testid="reference-file-button"]')as HTMLButtonElement).disabled).toBe(false);
 choose('reference-file',new File(['unit replacement'],'replacement.jpg',{type:'image/jpeg'}));await turns();expect(referenceUpload).toHaveBeenCalledOnce();expect(document.querySelector('[data-testid="reference-missing"]')).toBeNull();expect(editor.draft?.document.editor?.referenceImage?.hash).toBe('d'.repeat(64));
});
it.each([0,7])('R4 video reference captures current frame at %s seconds as PNG before publication',async time=>{
 const reference=vi.fn(async()=>{});
 instance=mount(Toolbar,{target:document.body,props:{safe:true,grid:false,reference:true,zoom:'fit',canUndo:false,canRedo:false,referenceAvailable:true,onAdd:vi.fn(),onSafe:vi.fn(),onGrid:vi.fn(),onZoom:vi.fn(),onReferenceToggle:vi.fn(),onReference:reference,onUndo:vi.fn(),onRedo:vi.fn(),onError:vi.fn()}});flushSync();
 choose('reference-file',new File(['unit video'],'reference.mp4',{type:'video/mp4'}));await turns();const video=document.querySelector('video')!;
 Object.defineProperties(video,{videoWidth:{value:2},videoHeight:{value:3},duration:{value:20}});video.dispatchEvent(new Event('loadedmetadata'));video.dispatchEvent(new Event('loadeddata'));flushSync();
 if(time){const input=document.querySelector('[data-testid="reference-time"]')as HTMLInputElement;input.value=String(time);input.dispatchEvent(new Event('change',{bubbles:true}));flushSync();expect((document.querySelector('[data-testid="reference-capture"]')as HTMLButtonElement).disabled).toBe(true);video.dispatchEvent(new Event('seeked'));flushSync();}
 (document.querySelector('[data-testid="reference-capture"]')as HTMLButtonElement).click();await turns();expect(video.currentTime).toBe(time);expect(draw).toHaveBeenCalledWith(video,0,0,2,3);expect(reference).toHaveBeenCalledWith(expect.objectContaining({type:'image/png'}),2,3);
});
it('R4 referenceDownload preserves a real binary Response through the configured HTTP client',async()=>{
 configureApi({origin:()=> 'test:',fetch:vi.fn(async()=>new Response(new Blob(['unit PNG response'],{type:'image/png'}),{headers:{'content-type':'image/png'}}))});
 const result=await createEditorService().referenceDownload({params:{hash:'e'.repeat(64)}});expect(result.ok).toBe(true);if(result.ok){expect(result.value).toBeInstanceOf(Blob);expect(result.value.type).toBe('image/png');}
});

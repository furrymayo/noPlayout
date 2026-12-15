// @vitest-environment happy-dom
import {flushSync,mount,unmount} from 'svelte';
import {afterEach,describe,expect,it,vi} from 'vitest';
import type {Document} from '../../../shared/designed';
import type {CodedPaneProps,DraftPanelProps,EditorService} from '../../../shared/editor-ui';
import example from '../../../../fixtures/designed/contract-example/document.json';
import Transfer from './ImportExportDialogs.svelte';
import Fields from './DataFieldsPane.svelte';
import Coded from './CodedPane.svelte';
import Fonts from '../FontImportDialog.svelte';
const instances:ReturnType<typeof mount>[]=[];afterEach(async()=>{for(const instance of instances.splice(0))await unmount(instance);document.body.innerHTML='';vi.restoreAllMocks();});
const kinds=['zip','folder','image','font','thumbnail']as const;
function select(input:HTMLInputElement,files:File[]){Object.defineProperty(input,'files',{configurable:true,value:files});input.dispatchEvent(new Event('change',{bubbles:true}));flushSync();if(files.length&&input.dataset.testid==='import-font-file'){(document.querySelector('[data-testid="import-font-permission"]')as HTMLInputElement).click();flushSync();(document.querySelector('[data-testid="import-font-confirm"]')as HTMLButtonElement).click();flushSync();}}
function rig(kind:typeof kinds[number]){
 const changed=vi.fn(),upload=vi.fn(async()=>({ok:true as const,value:{hash:'a'.repeat(64),asset:{mediaType:'image/png',extension:'png'}}})),font=vi.fn(async()=>({ok:true as const,value:structuredClone(example.fonts[0])}));
 const zip=vi.fn(async()=>({ok:true as const,value:{rows:[],issues:[]}})),folder=vi.fn(async()=>({ok:true as const,value:{rows:[],issues:[]}}));
 const service={assetUpload:upload,fontUpload:font,importZip:zip,importFolder:folder,libraryList:async()=>({ok:true as const,value:[]})}as unknown as EditorService;
 let id:string,file:File,name:string,request:ReturnType<typeof vi.fn>;
 if(kind==='zip'||kind==='folder'){
   instances.push(mount(Transfer,{target:document.body,props:{service,selection:{elementIds:[]},onSelectionChange:vi.fn(),onLibraryChange:changed,issues:[]}}));
   id=`u2-import-${kind}`;file=new File(['{}'],kind==='zip'?'review.zip':'manifest.json',{type:kind==='zip'?'application/zip':'application/json'});name=kind==='zip'?file.name:'package';request=kind==='zip'?zip:folder;
   if(kind==='folder'){Object.defineProperty(file,'webkitRelativePath',{value:'package/manifest.json'});Object.defineProperty(file,'arrayBuffer',{value:async()=>new Uint8Array([123,125]).buffer});}
 }else if(kind==='image'){
   const props:DraftPanelProps={draft:{document:structuredClone(example)as Document,documentRevision:4,editSequence:9,dirty:false},selection:{elementIds:[],fieldId:example.fields.find(field=>field.kind==='image')!.id},service,data:{},preview:undefined,onDocumentChange:changed,onSelectionChange:vi.fn(),onPreviewData:vi.fn(),onPreviewCommand:vi.fn()};instances.push(mount(Fields,{target:document.body,props}));id='u2-field-image-upload';file=new File(['image fixture'],'review.png',{type:'image/png'});name=file.name;request=upload;
 }else if(kind==='font'){
   instances.push(mount(Fonts,{target:document.body,props:{service,onImported:changed,onClose:vi.fn()}}));id='import-font-file';file=new File(['font fixture'],'Review.ttf',{type:'font/ttf'});name=file.name;request=font;
 }else{
   const props:CodedPaneProps={graphic:{id:'coded',kind:'coded',name:'Coded',revision:4,warnings:[],usedInRundownItems:0},metadata:{name:'Coded',defaults:{}},detail:{id:'coded',name:'Coded',manifestId:'portable',current:'b'.repeat(64),manifestUrl:'/library/coded.json',versions:[],thumbnails:[],manifest:{id:'portable',name:'Coded'}},selection:{elementIds:[]},service,preview:undefined,onSelectionChange:vi.fn(),onCodedMetadataChange:changed,onPreviewCommand:vi.fn()};instances.push(mount(Coded,{target:document.body,props}));id='u2-coded-thumbnail-file';file=new File(['thumbnail fixture'],'thumbnail.png',{type:'image/png'});name=file.name;request=upload;
 }
 flushSync();return{id,file,name,request,changed,input:document.querySelector(`[data-testid="${id}"]`)as HTMLInputElement};
}
describe('shared app-styled U2 file pickers (handler-only fixtures, no native picker)',()=>{
 it.each(kinds)('%s hides native chrome, opens through its app button and reaches the existing handler',async kind=>{
   const r=rig(kind);expect(r.input.hidden).toBe(true);expect(r.input.closest('.file-picker')).not.toBeNull();
   const button=document.querySelector(`[data-testid="${r.id}-button"]`)as HTMLButtonElement;expect(button).not.toBeNull();expect(button.disabled).toBe(false);const clicked=vi.spyOn(r.input,'click').mockImplementation(()=>{});button.click();expect(clicked).toHaveBeenCalledOnce();expect(r.request).not.toHaveBeenCalled();
   select(r.input,[r.file]);await vi.waitFor(()=>expect(r.changed).toHaveBeenCalledOnce());expect(r.request).toHaveBeenCalledOnce();expect(r.input.value).toBe('');expect(document.querySelector(`[data-testid="${r.id}-name"]`)?.textContent).toBe(r.name);
   if(kind==='folder')expect(r.request.mock.calls[0][0].body.files[0].path).toBe('manifest.json');else expect(r.request.mock.calls[0][0].body.file).toBe(r.file);
 });
 it.each(kinds)('%s cancel before/after choosing leaves handler state and displayed choice unchanged',async kind=>{
   const r=rig(kind);r.input.dispatchEvent(new Event('cancel'));select(r.input,[]);expect(r.request).not.toHaveBeenCalled();expect(r.changed).not.toHaveBeenCalled();expect(document.querySelector(`[data-testid="${r.id}-name"]`)).toBeNull();
   select(r.input,[r.file]);await vi.waitFor(()=>expect(r.changed).toHaveBeenCalledOnce());const submitted=r.changed.mock.calls[0][0];r.input.dispatchEvent(new Event('cancel'));select(r.input,[]);await Promise.resolve();flushSync();expect(r.request).toHaveBeenCalledOnce();expect(r.changed).toHaveBeenCalledOnce();expect(r.changed.mock.calls[0][0]).toBe(submitted);expect(document.querySelector(`[data-testid="${r.id}-name"]`)?.textContent).toBe(r.name);
 });
});

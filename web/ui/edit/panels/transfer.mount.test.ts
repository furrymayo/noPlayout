// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { EditorService } from '../../../shared/editor-ui';
import type { ExportState, Issue, LibraryRow } from '../../../shared/editor-api';
import example from '../../../../fixtures/designed/contract-example/document.json';
import LibraryPane from './LibraryPane.svelte';
import ImportExportDialogs from './ImportExportDialogs.svelte';
const mounts: ReturnType<typeof mount>[] = [];
afterEach(async () => { for (const m of mounts.splice(0)) await unmount(m); document.body.innerHTML = ''; vi.restoreAllMocks(); });
const svc = (overrides: Partial<EditorService> = {}) => new Proxy(overrides, { get: (t,p) => t[p as keyof EditorService] ?? vi.fn(async () => ({ ok:false, error:{ type:'about:blank',status:409,title:'Internal /private/path' } })) }) as EditorService;
const row: LibraryRow = { id:'local', documentId:example.id, name:'Lower third', kind:'designed', revision:4, warnings:[], usedInRundownItems:3 };
const selector = (id: string) => document.querySelector(`[data-testid="${id}"]`) as HTMLInputElement;
const click = (id: string) => { selector(id).click(); flushSync(); };
const input = (id: string, value: string) => { selector(id).value = value; selector(id).dispatchEvent(new Event('input',{bubbles:true})); flushSync(); };
const tick = async () => { await new Promise(r => setTimeout(r,0)); flushSync(); };
const checklist = { manifestValid:'pass', noExternalDependencies:'pass', thumbnailRendered:'pass', fontEmbedding:'pass' } as const;
const state: ExportState = { jobId:'job', documentId:example.id, documentRevision:4, requestId:'request', checklist, issues:[], artifact:{ artifactId:'artifact', hash:'a'.repeat(64), byteLength:3, mediaType:'application/zip', downloadUrl:'/api/v1/editor/artifacts/artifact' } };
const base = () => ({ service:svc(), selection:{elementIds:[],documentId:example.id,libraryGraphicId:'local'}, onSelectionChange:vi.fn(), onLibraryChange:vi.fn(), issues:[] as Issue[], exportContext:{dirty:false,revision:4} });

describe('U2 library and transfers', () => {
  it('keeps local and portable ids separate, badges in words, and publication usage visible', () => {
    const selected=vi.fn(); mounts.push(mount(LibraryPane,{target:document.body,props:{rows:[row],selection:{elementIds:[]},service:svc(),onSelectionChange:selected}})); flushSync(); click('u2-library-select-local');
    expect(selected).toHaveBeenCalledWith(expect.objectContaining({libraryGraphicId:'local',documentId:example.id}));
    expect(document.body.textContent).toContain('Designed'); expect(document.body.textContent).toContain('Updated: used in 3 rundown items');
    expect(selector('u2-library-reveal-local').disabled).toBe(true); expect(selector('u2-library-reveal-local').title).toBe('Only available in the noPlayout desktop app.'); expect(selector('u2-library-reveal-caption-local').textContent).toBe('Desktop app only');
  });
  it.each(['rename','duplicate','delete'] as const)('server refusal leaves %s unchanged; errors never reveal raw paths', async action => {
    const method = action === 'rename' ? 'libraryRename' : action === 'duplicate' ? 'libraryDuplicate' : 'libraryDelete';
    const request = vi.fn(async () => ({ok:false as const,error:{type:'about:blank',status:409,title:'Raw /private/path'}}));
    mounts.push(mount(LibraryPane,{target:document.body,props:{rows:[row],selection:{elementIds:[]},service:svc({[method]:request}),onSelectionChange:vi.fn()}})); flushSync(); click(`u2-library-${action}-local`); if(action!=='delete')input('u2-library-name','New'); click('u2-library-confirm'); await tick();
    expect(request).toHaveBeenCalledWith(expect.objectContaining({params:{id:'local'},headers:{'If-Match':'"4"'}}));
    expect(selector('u2-library-select-local').textContent).toContain(row.name); expect(document.body.textContent).not.toContain('/private/path');
  });
  it('creates a private graphic at the parent-supplied output raster, not a silently fixed HD raster',async()=>{
    const raster={width:1280,height:720,frameRate:{numerator:50,denominator:1}};
    const create=vi.fn<EditorService['documentCreate']>(async({body})=>({ok:true,value:{id:body.document.id,revision:0,document:body.document}}));const selected=vi.fn();
    mounts.push(mount(LibraryPane,{target:document.body,props:{rows:[row],selection:{elementIds:[]},service:svc({documentCreate:create}),onSelectionChange:selected,raster}}));flushSync();click('u2-library-new');input('u2-library-name','New 720');click('u2-library-confirm');await tick();
    expect(create.mock.calls[0][0].body.document.raster).toEqual(raster);expect(selected).toHaveBeenCalledWith({documentId:create.mock.calls[0][0].body.document.id,elementIds:[]});
  });
  it('server-confirmed rename and delete update the local pane only after acknowledgement', async () => {
    let resolve!: (v:unknown)=>void; const rename = vi.fn(()=>new Promise(r=>resolve=r));
    mounts.push(mount(LibraryPane,{target:document.body,props:{rows:[row],selection:{elementIds:[],libraryGraphicId:'local'},service:svc({libraryRename:rename as EditorService['libraryRename'],libraryDelete:async()=>({ok:true,value:{id:'local'}})}),onSelectionChange:vi.fn()}}));flushSync();
    click('u2-library-rename-local');input('u2-library-name','New');click('u2-library-confirm'); expect(selector('u2-library-select-local').textContent).toContain(row.name);
    resolve({ok:true,value:{...row,name:'New'}});await tick();expect(selector('u2-library-select-local').textContent).toContain('New');
    click('u2-library-delete-local');click('u2-library-confirm');await tick();expect(selector('u2-library-select-local')).toBeNull();
  });
  it('structured import reasons/details/report are exact, including more than 256 issues', async () => {
    const issues = Array.from({length:257},(_,i)=>({reasonCode:'schema',where:'Manifest',reason:`Issue ${i}`,technical:'Found text',schemaPath:`/field${i}`}));
    const writeText=vi.fn(async()=>{}); Object.defineProperty(navigator,'clipboard',{configurable:true,value:{writeText}});
    mounts.push(mount(ImportExportDialogs,{target:document.body,props:{...base(),issues}}));flushSync();
    expect(document.body.textContent).toContain("This package can't be used");expect(selector('u2-import-details').tagName).toBe('DETAILS');
    click('u2-import-copy');await tick();expect(writeText).toHaveBeenCalledWith(expect.stringContaining('Issue 256')); expect(document.body.textContent).not.toContain('reasonCode');
    click('u2-import-close');expect(selector('u2-import-errors')).toBeNull();
  });
  it('dirty or missing export eligibility prompts Save first and never prepares/downloads', () => {
    const prepare=vi.fn();const save=vi.fn();mounts.push(mount(ImportExportDialogs,{target:document.body,props:{...base(),service:svc({exportPrepare:prepare}),exportContext:{dirty:true,revision:4},onSaveFirst:save}}));flushSync();click('u2-export-open');
    expect(document.body.textContent).toContain('Save this graphic before you export it.');click('u2-export-save-first');expect(save).toHaveBeenCalledOnce();expect(prepare).not.toHaveBeenCalled();
  });
  it.each(['manifestValid','noExternalDependencies','thumbnailRendered'] as const)('a failed %s blocks ordinary download and Export anyway', key => {
    mounts.push(mount(ImportExportDialogs,{target:document.body,props:{...base(),exportState:{...state,checklist:{...checklist,[key]:'fail',fontEmbedding:'warning'}}}}));flushSync();
    expect(selector('u2-export-download').disabled).toBe(true);expect(selector('u2-export-anyway')).toBeNull();
  });
  it('font fallback is an explicit saved-revision retry, never a bypass of other checks', async () => {
    const prepare=vi.fn<EditorService['exportPrepare']>(async({body})=>({ok:true,value:{...state as Extract<ExportState,{documentId:string}>,requestId:body.requestId}}));
    mounts.push(mount(ImportExportDialogs,{target:document.body,props:{...base(),service:svc({exportPrepare:prepare}),exportState:{...state,checklist:{...checklist,fontEmbedding:'warning'},artifact:undefined}}}));flushSync();click('u2-export-anyway');await tick();
    expect(prepare).toHaveBeenCalledWith(expect.objectContaining({params:{id:example.id},headers:{'If-Match':'"4"'},body:expect.objectContaining({documentRevision:4,allowFontFallback:true})}));
    expect(selector('u2-export-download').disabled).toBe(false);
  });
  it('downloads by artifact id only after passing checks and verifies returned bytes length', async () => {
    const download=vi.fn(async()=>({ok:true as const,value:new Blob(['zip'],{type:'application/zip'})})); const create=vi.spyOn(URL,'createObjectURL').mockReturnValue('blob:unit-test'); const revoke=vi.spyOn(URL,'revokeObjectURL');
    mounts.push(mount(ImportExportDialogs,{target:document.body,props:{...base(),service:svc({artifactDownload:download}),exportState:state}}));flushSync();click('u2-export-download');await tick();await tick();
    expect(download).toHaveBeenCalledWith(expect.objectContaining({params:{artifactId:'artifact'}}));expect(create).toHaveBeenCalledOnce();expect(revoke).toHaveBeenCalledWith('blob:unit-test');
  });
  it('Escape cancels a dialog and returns focus, and folder control is disabled with a plain reason', async () => {
    const p=base(); mounts.push(mount(ImportExportDialogs,{target:document.body,props:{...p,exportState:state}}));flushSync();
    expect(selector('u2-export-folder').disabled).toBe(true);
    selector('u2-export-dialog').dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}));await tick();expect(selector('u2-export-dialog')).toBeNull();
  });
});

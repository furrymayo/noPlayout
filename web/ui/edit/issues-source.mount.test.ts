// @vitest-environment happy-dom
import {flushSync,mount,unmount} from 'svelte';
import {afterEach,expect,it,vi} from 'vitest';
import type {EditorService} from '../../shared/editor-ui';
import type {Document} from '../../shared/designed';
import type {Issue} from '../../shared/editor-api';
import example from '../../../fixtures/designed/contract-example/document.json';
import Edit from './Edit.svelte';
import Transfer from './panels/ImportExportDialogs.svelte';
import {EditorWorkspace} from './store.svelte';
const mounts:ReturnType<typeof mount>[]=[];
afterEach(async()=>{for(const instance of mounts.splice(0))await unmount(instance);document.body.innerHTML='';vi.restoreAllMocks();});
const turns=async()=>{for(let i=0;i<30;i++)await Promise.resolve();flushSync();};
const issue:Issue={reasonCode:'runtimeUnavailable',where:'assets/private-fixture.png',reason:'The Designed runtime isn’t available in this build.',technical:'private engine diagnostic\nsecond technical line'};
const titles={import:"This package can't be used",save:"Couldn't save this graphic",preview:"Couldn't preview this graphic"};
const hints={import:'Most of these can only be fixed in the package itself. Copy the report and send it to whoever made the package.',save:"Nothing was saved, so the Library and Playout haven't changed. Your changes are still here; Save again once the problem above is fixed.",preview:"Your changes are still here, and outputs aren't affected. Close this, then choose Try again on the canvas."};
function click(id:string){const el=document.querySelector(`[data-testid="${id}"]`)as HTMLButtonElement;expect(el,id).not.toBeNull();el.click();flushSync();}
async function rig(previewFailure=false,failedStatus=false){
 const doc=structuredClone(example)as Document;doc.editor={elements:{}};
 const refused=()=>({ok:false as const,error:{type:'about:blank',status:422,title:'Fixture refusal',issues:[issue]}});
 const service={libraryList:async()=>({ok:true,value:[]}),fontsList:async()=>({ok:true,value:[]}),documentGet:async()=>({ok:true,value:{id:doc.id,document:doc,revision:1}}),documentSave:vi.fn(async()=>refused()),
 previewStart:async({body}:Parameters<EditorService['previewStart']>[0])=>previewFailure?({ok:true,value:{...body,leaseId:'lease',sourceKind:'designed',state:'starting'}}):({ok:false,error:{type:'about:blank',status:503,title:'No preview'}}),previewLoad:async({body}:Parameters<EditorService['previewLoad']>[0])=>failedStatus?({ok:true,value:{...body,leaseId:'lease',sourceKind:'designed',state:'failed',issues:[issue]}}):refused(),previewFrames:async()=>({ok:true,value:{async *[Symbol.asyncIterator](){}}}),previewStop:async({body}:Parameters<EditorService['previewStop']>[0])=>({ok:true,value:{...body,sourceKind:'designed',state:'stopped'}})}as unknown as EditorService;
 const editor=new EditorWorkspace(service,()=>1);await editor.select({documentId:doc.id,elementIds:[]});
 mounts.push(mount(Edit,{target:document.body,props:{editor,components:{ImportExportDialogs:Transfer}}}));await turns();return editor;
}
it.each(['save','preview']as const)('§11 real %s refusal is source-tagged; row hides paths/technical while Copy report preserves them',async source=>{
 const editor=await rig(source==='preview');if(source==='save'){await editor.save();await turns();}
 const dialog=document.querySelector('[data-testid="u2-import-errors"]')!;expect(dialog).not.toBeNull();expect(dialog.getAttribute('aria-label')).toBe(titles[source]);expect(dialog.textContent).toContain(hints[source]);expect(dialog.textContent).not.toContain(hints.import);expect(dialog.textContent).not.toContain(issue.where);expect(dialog.textContent).not.toContain('private engine diagnostic');expect(dialog.textContent).toContain(issue.reason);expect(dialog.querySelector('[data-testid="u2-import-details"]')).toBeNull();
 const writeText=vi.fn(async()=>{});Object.defineProperty(navigator,'clipboard',{configurable:true,value:{writeText}});click('u2-import-copy');await turns();expect(writeText).toHaveBeenCalledWith(`${titles[source]}\n\n${issue.where}: ${issue.reason}\n${issue.technical}`);
});
it('§11 real import keeps its own title, hint and inline technical line, then copies a titled report',async()=>{
 const service={importZip:async()=>({ok:false,error:{type:'about:blank',status:422,title:'Refused',issues:[issue]}})}as unknown as EditorService;
 mounts.push(mount(Transfer,{target:document.body,props:{service,selection:{elementIds:[]},issues:[],onSelectionChange:vi.fn(),onLibraryChange:vi.fn()}}));flushSync();const file=document.querySelector('[data-testid="u2-import-zip"]')as HTMLInputElement;Object.defineProperty(file,'files',{value:[new File(['zip'],'Graphic.zip')]});file.dispatchEvent(new Event('change',{bubbles:true}));await turns();
 const dialog=document.querySelector('[data-testid="u2-import-errors"]')!;expect(dialog.getAttribute('aria-label')).toBe(titles.import);expect(dialog.textContent).toContain(hints.import);expect(dialog.textContent).toContain(`${issue.where}: ${issue.reason}`);expect(dialog.textContent).toContain('private engine diagnostic');expect(dialog.textContent).not.toContain('second technical line');expect(dialog.querySelector('[data-testid="u2-import-details"]')).toBeNull();
 const writeText=vi.fn(async()=>{});Object.defineProperty(navigator,'clipboard',{configurable:true,value:{writeText}});click('u2-import-copy');await turns();expect(writeText).toHaveBeenCalledWith(`${titles.import}\n\n${issue.where}: ${issue.reason}\n${issue.technical}`);
});
it('§11 an accepted failed preview status has preview copy, not import copy',async()=>{
 await rig(true,true);const dialog=document.querySelector('[data-testid="u2-import-errors"]')!;expect(dialog.getAttribute('aria-label')).toBe(titles.preview);expect(dialog.textContent).toContain(hints.preview);expect(dialog.textContent).not.toContain(issue.where);expect(dialog.textContent).not.toContain('private engine diagnostic');
});
it('§11 last source wins for the same issue code and object when Save replaces preview and preview replaces Save',async()=>{
 const editor=await rig(true);expect(document.querySelector('[role="dialog"]')?.getAttribute('aria-label')).toBe(titles.preview);await editor.save();await turns();expect(document.querySelector('[role="dialog"]')?.getAttribute('aria-label')).toBe(titles.save);
 editor.setVisible(false);editor.setVisible(true);await turns();expect(document.querySelector('[role="dialog"]')?.getAttribute('aria-label')).toBe(titles.preview);expect(document.querySelector('[role="dialog"]')?.textContent).toContain(hints.preview);
});

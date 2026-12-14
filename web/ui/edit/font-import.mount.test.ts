// @vitest-environment happy-dom
import {flushSync,mount,unmount} from 'svelte';
import {afterEach,expect,it,vi} from 'vitest';
import type {Document,FontRecord} from '../../shared/designed';
import type {EditorService} from '../../shared/editor-ui';
import example from '../../../fixtures/designed/contract-example/document.json';
import Edit from './Edit.svelte';
import {EditorWorkspace} from './store.svelte';
const instances:ReturnType<typeof mount>[]=[];
afterEach(async()=>{for(const instance of instances.splice(0))await unmount(instance);document.body.innerHTML='';});
const el=(id:string)=>document.querySelector(`[data-testid="${id}"]`) as HTMLInputElement & HTMLDetailsElement;
const click=(id:string)=>{expect(el(id),id).not.toBeNull();el(id).click();flushSync();};
const settle=async()=>{for(let i=0;i<25;i++)await Promise.resolve();flushSync();};
const font=(hash='b'):FontRecord=>({...structuredClone(example.fonts[0]),hash:hash.repeat(64),family:'Example Sans',weight:700,embedding:{...example.fonts[0].embedding,verdict:'allowed',licence:'attested'}} as FontRecord);
function choose(name='Example.ttf',size=4){const file=new File(['x'.repeat(size)],name);Object.defineProperty(el('import-font-file'),'files',{configurable:true,value:[file]});el('import-font-file').dispatchEvent(new Event('change',{bubbles:true}));flushSync();return file;}
async function rig(open=true,fonts:FontRecord[]=[],upload?:EditorService['fontUpload']){
 const doc=structuredClone(example)as Document;doc.elements=[];doc.fields=[];doc.segments.forEach(s=>s.tracks=[]);doc.updateTransitions=[];doc.actions=[];doc.fonts=[];doc.editor={elements:{}};
 const fontUpload=vi.fn<EditorService['fontUpload']>(upload??(async()=>({ok:true,value:font()})));
 const service={documentGet:async()=>({ok:true,value:{id:doc.id,document:doc,revision:1}}),libraryList:async()=>({ok:true,value:[]}),fontsList:async()=>({ok:true,value:fonts}),fontUpload,previewStart:async()=>({ok:false,error:{type:'about:blank',title:'Unavailable',status:503}})}as unknown as EditorService;
 const editor=new EditorWorkspace(service,()=>1);if(open)await editor.select({documentId:doc.id,elementIds:[]});
 instances.push(mount(Edit,{target:document.body,props:{editor,components:{LibraryPane:(await import('./panels/LibraryPane.svelte')).default}}}));await settle();return {editor,fontUpload};
}
it('F1 empty Fonts opens without a graphic, imports and keeps its session disclosure state',async()=>{
 const {editor,fontUpload}=await rig(false);expect(el('library-fonts').open).toBe(true);expect(el('library-fonts').textContent).toContain('Fonts (0)');expect(document.body.textContent).toContain('No fonts yet. Text and clocks need one.');
 click('library-import-font');expect(el('import-font-dialog')).not.toBeNull();choose();click('import-font-permission');click('import-font-confirm');await settle();expect(fontUpload).toHaveBeenCalledOnce();expect(editor.draft).toBeUndefined();expect(editor.fonts).toHaveLength(1);expect(el('library-fonts').open).toBe(true);expect(el('library-fonts').textContent).toContain('Fonts (1)');expect(el('library-fonts').textContent).toContain('Example Sans · 700');
 el('library-fonts').open=false;el('library-fonts').dispatchEvent(new Event('toggle'));flushSync();editor.fonts=[font(),font('c')];flushSync();expect(el('library-fonts').open).toBe(false);
});
it('F1 starts closed for existing fonts, including Coded selection',async()=>{
 const {editor}=await rig(false,[font()]);editor.selection={libraryGraphicId:'coded',elementIds:[]};flushSync();expect(el('library-fonts').open).toBe(false);expect(el('library-fonts').textContent).toContain('Fonts (1)');
});
it('F1 keeps Fonts available in the Coded view and remembers disclosure across Edit mounts',async()=>{
 const {editor}=await rig(false,[font()]);editor.coded={row:{id:'coded',kind:'coded',name:'Coded',revision:1,warnings:[],usedInRundownItems:0},metadata:{name:'Coded',defaults:{}},detail:{id:'coded',name:'Coded',manifestId:'coded',current:'c'.repeat(64),manifestUrl:'/library/manifest.json',versions:[],thumbnails:[],manifest:{id:'coded',name:'Coded'}},editSequence:0,dirty:false};flushSync();expect(document.querySelector('.coded-banner')?.textContent).toContain('Coded graphic:');expect(el('library-fonts')).not.toBeNull();
 el('library-fonts').open=true;el('library-fonts').dispatchEvent(new Event('toggle'));flushSync();await unmount(instances.pop()!);
 instances.push(mount(Edit,{target:document.body,props:{editor,components:{LibraryPane:(await import('./panels/LibraryPane.svelte')).default}}}));await settle();expect(el('library-fonts').open).toBe(true);click('library-import-font');expect(el('import-font-dialog')).not.toBeNull();expect(el('import-font-permission').checked).toBe(false);
});
it.each(['text','clock']as const)('F2 %s refusal imports, adds and selects with the just-imported font; Cancel adds nothing',async kind=>{
 const {editor}=await rig();click(`add-${kind}`);expect(el('editor-error').textContent).toContain('Text and clocks need a font. Import one first.');click('refusal-import-font');click('import-font-cancel');expect(editor.draft!.document.elements).toHaveLength(0);expect(el('editor-error')).toBeNull();
 click(`add-${kind}`);click('refusal-import-font');choose();click('import-font-permission');click('import-font-confirm');await settle();expect(el('import-font-dialog')).toBeNull();const added=editor.draft!.document.elements.at(-1)!;expect(added).toMatchObject({kind,properties:{style:{font:{hash:font().hash}}}});expect(editor.selection.elementIds).toEqual([added.id]);
});
it('add chooses the first allowed font, not an unknown document or app font',async()=>{
 const denied={...font('a'),embedding:{...font().embedding,verdict:'unknown'}}as FontRecord;
 const {editor}=await rig(true,[denied,font()]);click('add-text');expect(editor.draft!.document.elements.at(-1)).toMatchObject({kind:'text',properties:{style:{font:{hash:font().hash}}}});
});
it('F3 Properties opens the shared dialog, applies imported font, and has no inline permission',async()=>{
 const {editor}=await rig(true,[font('c')]);click('add-text');expect(document.querySelector('[data-testid="properties"] input[type=checkbox][data-testid="font-licence"]')).toBeNull();click('property-import-font');choose();click('import-font-permission');click('import-font-confirm');await settle();expect(editor.draft!.document.elements.at(-1)).toMatchObject({properties:{style:{font:{hash:font().hash}}}});
});
it('F4 resets permission on every open and file change; guarded Import sends the explicit tick',async()=>{
 const {fontUpload}=await rig(false);click('library-import-font');expect(el('import-font-permission').checked).toBe(false);expect(el('import-font-confirm').disabled).toBe(true);expect(el('import-font-confirm').title).toBe('Choose a font file and confirm you have permission.');
 click('import-font-confirm');expect(fontUpload).not.toHaveBeenCalled();choose();expect(el('import-font-confirm').disabled).toBe(true);click('import-font-permission');expect(el('import-font-confirm').disabled).toBe(false);choose('Other.otf');expect(el('import-font-permission').checked).toBe(false);expect(el('import-font-confirm').disabled).toBe(true);
 click('import-font-permission');click('import-font-cancel');click('library-import-font');expect(el('import-font-permission').checked).toBe(false);expect(el('import-font-file-name')).toBeNull();const file=choose();click('import-font-permission');click('import-font-confirm');await settle();expect(fontUpload).toHaveBeenCalledWith(expect.objectContaining({body:{file,redistributionConfirmed:true}}));
});
it.each(['Example.woff2','Example.ttc','empty.ttf'])('F4 refuses unsupported %s without upload, keeps the chosen file and tick',async name=>{
 const {fontUpload}=await rig(false);click('library-import-font');choose(name,name==='empty.ttf'?0:4);click('import-font-permission');click('import-font-confirm');await settle();expect(fontUpload).not.toHaveBeenCalled();expect(el('import-font-error').textContent).toBe('Choose a TTF or OTF font file of 16 MB or less.');expect(el('import-font-permission').checked).toBe(true);expect(el('import-font-file-name').textContent).toBe(name);
});
it('F4 upload errors stay inside, preserve file/tick for retry and never show raw engine text',async()=>{
 const {fontUpload}=await rig(false,[],async()=>({ok:false,error:{type:'about:blank',status:503,title:'private diagnostic'}}));click('library-import-font');choose();click('import-font-permission');click('import-font-confirm');await settle();expect(el('import-font-error').textContent).toBe("The file couldn't be added. Try again.");expect(el('import-font-permission').checked).toBe(true);expect(el('import-font-file-name').textContent).toBe('Example.ttf');expect(document.body.textContent).not.toContain('private diagnostic');click('import-font-confirm');await settle();expect(fontUpload).toHaveBeenCalledTimes(2);
});
it('F4 refuses an engine font whose embedding verdict is unknown',async()=>{
 const denied={...font(),embedding:{...font().embedding,verdict:'unknown'}}as FontRecord;
 const {editor}=await rig(false,[],async()=>({ok:true,value:denied}));click('library-import-font');choose();click('import-font-permission');click('import-font-confirm');await settle();expect(el('import-font-error').textContent).toBe("noPlayout can't use this font: its licence doesn't allow embedding, or doesn't say. Choose another font.");expect(editor.fonts).toHaveLength(0);expect(el('import-font-permission').checked).toBe(true);
});
it.each([413,422])('F4 server file refusal %s uses the supported-file message, not engine detail',async status=>{
 const {fontUpload}=await rig(false,[],async()=>({ok:false,error:{type:'about:blank',status,title:'private diagnostic'}}));click('library-import-font');choose();click('import-font-permission');click('import-font-confirm');await settle();expect(fontUpload).toHaveBeenCalledOnce();expect(el('import-font-error').textContent).toBe('Choose a TTF or OTF font file of 16 MB or less.');expect(el('import-font-permission').checked).toBe(true);
});
it('F4 refuses oversize files without upload and clears consent when the same file is picked again',async()=>{
 const {fontUpload}=await rig(false);click('library-import-font');const file=choose();Object.defineProperty(file,'size',{value:16*1024*1024+1});click('import-font-permission');click('import-font-confirm');await settle();expect(fontUpload).not.toHaveBeenCalled();expect(el('import-font-error').textContent).toBe('Choose a TTF or OTF font file of 16 MB or less.');choose();expect(el('import-font-permission').checked).toBe(false);
});
it('F2 uses the just-imported font even if another allowed font arrives while the dialog is open',async()=>{
 const {editor}=await rig();click('add-clock');click('refusal-import-font');editor.fonts=[font('c')];choose();click('import-font-permission');click('import-font-confirm');await settle();expect(editor.draft!.document.elements.at(-1)).toMatchObject({kind:'clock',properties:{style:{font:{hash:font().hash}}}});
});
it('add skips an unknown document font as well as an unknown app font',async()=>{
 const {editor}=await rig(true,[font()]);editor.draft!.document.fonts=[{...font('a'),embedding:{...font().embedding,verdict:'unknown'}}as FontRecord];click('add-text');expect(editor.draft!.document.elements.at(-1)).toMatchObject({kind:'text',properties:{style:{font:{hash:font().hash}}}});
});
it('closing a pending upload retires it; a late success cannot add an element',async()=>{
 let resolve!:(value:Awaited<ReturnType<EditorService['fontUpload']>>)=>void;const {editor}=await rig(true,[],()=>new Promise(r=>resolve=r));click('add-text');click('refusal-import-font');choose();click('import-font-permission');click('import-font-confirm');expect(el('import-font-confirm').textContent).toBe('Working…');click('import-font-cancel');resolve({ok:true,value:font()});await settle();expect(editor.draft!.document.elements).toHaveLength(0);expect(editor.fonts).toHaveLength(0);
});

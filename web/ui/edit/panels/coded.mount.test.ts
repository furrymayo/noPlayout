// @vitest-environment happy-dom
import { flushSync,mount,unmount } from 'svelte';
import { afterEach,describe,expect,it,vi } from 'vitest';
import type { CodedPaneProps,EditorService } from '../../../shared/editor-ui';
import CodedPane from './CodedPane.svelte';
const instances:ReturnType<typeof mount>[]=[];afterEach(async()=>{for(const i of instances.splice(0))await unmount(i);document.body.innerHTML='';});
const props=():CodedPaneProps=>({graphic:{id:'coded',kind:'coded',name:'Example',revision:4,warnings:[],usedInRundownItems:2},metadata:{name:'Example',defaults:{score:2}},detail:{id:'coded',name:'Example',manifestId:'portable',thumbnails:[],current:'b'.repeat(64),manifestUrl:'/library/code.json',versions:[],manifest:{id:'portable',name:'Example',stepCount:3,schema:{type:'object',properties:{score:{type:'number',default:0}}}}},selection:{elementIds:[],libraryGraphicId:'coded'},service:new Proxy({}, {get:(target,key)=>(target as Partial<EditorService>)[key as keyof EditorService]??vi.fn(async()=>({ok:false,error:{status:409,type:'about:blank',title:'/private/raw'}}))}) as EditorService,preview:{state:'running',sourceKind:'coded',leaseId:'lease',documentRevision:4,editSequence:2,draftHash:'a'.repeat(64),requestId:'load',timeMs:0,paused:false,loop:false},onSelectionChange:vi.fn(),onCodedMetadataChange:vi.fn(),onPreviewCommand:vi.fn()});
const el=(id:string)=>document.querySelector(`[data-testid="${id}"]`) as HTMLInputElement;
const click=(id:string)=>{el(id).click();flushSync();};const tick=async()=>{await new Promise(r=>setTimeout(r,0));flushSync();};
describe('U2 coded lock',()=>{
  it('shows Coded field links as read-only tags without adding any field-definition editor',()=>{
    const p=props();instances.push(mount(CodedPane,{target:document.body,props:{...p,linkedUses:[{fieldId:'score',fieldLabel:'Score',itemId:'item',itemName:'Scorebug',takeId:10,variableId:'v',variableName:'Home score'}]}}));flushSync();expect(document.body.textContent).toContain('⇄ Home score');expect(document.querySelector('[data-testid="u2-field-id"]')).toBeNull();
  });
  it('uses real manifest stepCount, exact banner and schema form, without design tree/toolbar/seek/pause/loop',()=>{
    const p=props();instances.push(mount(CodedPane,{target:document.body,props:p}));flushSync();
    expect(document.body.textContent).toContain('Coded graphic: built outside noPlayout. You can change its name, thumbnail and default data. The design is locked.');
    expect(el('u2-coded-step-2')).toBeTruthy();expect(el('u2-coded-step-3')).toBeNull();click('u2-coded-step-2');
    expect(p.onPreviewCommand).toHaveBeenCalledWith(expect.objectContaining({kind:'playCoded',target:{segment:'step',step:2},leaseId:'lease',draftHash:'a'.repeat(64)}));
    for(const id of ['u2-scrub','u2-pause','u2-loop','elements','toolbar'])expect(el(id)).toBeNull();
  });
  it('keeps local name/default edits private until Apply; rejects invalid numbers and never changes code',()=>{
    const p=props();const original=structuredClone(p.detail);instances.push(mount(CodedPane,{target:document.body,props:p}));flushSync();
    const field=document.querySelector('[data-testid="field-score"] input') as HTMLInputElement;field.value='-';field.dispatchEvent(new Event('input',{bubbles:true}));flushSync();click('u2-coded-apply');expect(p.onCodedMetadataChange).not.toHaveBeenCalled();
    field.value='12';field.dispatchEvent(new Event('input',{bubbles:true}));el('u2-coded-name').value='New';el('u2-coded-name').dispatchEvent(new Event('input',{bubbles:true}));flushSync();click('u2-coded-apply');
    expect(p.onCodedMetadataChange).toHaveBeenCalledWith({name:'New',defaults:{score:12}},expect.objectContaining({transactionId:expect.any(String)}));expect(p.detail).toEqual(original);
  });
  it('Capture from canvas rejects mismatched frame identity and displays only a plain error',async()=>{
    const p=props();p.service.previewCaptureCurrent=vi.fn<EditorService['previewCaptureCurrent']>(async()=>({ok:true,value:{leaseId:'other',documentRevision:4,editSequence:2,requestId:'r',draftHash:'a'.repeat(64),frameSeq:1,segmentId:'in',timeMs:0,raster:{width:1920,height:1080,frameRate:{numerator:60000,denominator:1001}},sourceKind:'coded',mediaType:'image/png',hash:'c'.repeat(64),clean:true,captureId:'capture',downloadUrl:'/api/v1/editor/captures/capture'}}));instances.push(mount(CodedPane,{target:document.body,props:p}));flushSync();click('u2-coded-capture');await tick();expect(p.onCodedMetadataChange).not.toHaveBeenCalled();expect(document.body.textContent).not.toContain('/private/raw');
  });
  it('Capture succeeds only with the exact current lease/revision/sequence/hash and response request id',async()=>{
    const p=props();p.service.previewCaptureCurrent=vi.fn<EditorService['previewCaptureCurrent']>(async({body})=>({ok:true,value:{...body,frameSeq:1,segmentId:'in',timeMs:0,raster:{width:1920,height:1080,frameRate:{numerator:60000,denominator:1001}},sourceKind:'coded',mediaType:'image/png',hash:'c'.repeat(64),clean:true,captureId:'capture',downloadUrl:'/api/v1/editor/captures/capture'}}));instances.push(mount(CodedPane,{target:document.body,props:p}));flushSync();click('u2-coded-capture');await tick();expect(p.onCodedMetadataChange).toHaveBeenCalledWith(expect.objectContaining({thumbnail:{kind:'capture',captureId:'capture'}}),expect.anything());
  });
});

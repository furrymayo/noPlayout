// @vitest-environment happy-dom
import {flushSync,mount,tick,unmount} from 'svelte';
import {afterEach,beforeEach,describe,expect,it,vi} from 'vitest';
import type {CodedPaneProps,DraftPanelProps,EditorService} from '../../../shared/editor-ui';
import type {Document} from '../../../shared/designed';
import type {RegisterSaveGuard} from '../fields/links';
import example from '../../../../fixtures/designed/contract-example/document.json';
import Timeline from './TimelinePane.svelte';
import Coded from './CodedPane.svelte';
import Fields from './DataFieldsPane.svelte';
import Harness from './testing/PanelHarness.svelte';
import Combined from './testing/CombinedGuardHarness.svelte';
import {nativeSelects} from './testing/dom';
const instances:ReturnType<typeof mount>[]=[];beforeEach(nativeSelects);afterEach(async()=>{for(const i of instances.splice(0))await unmount(i);document.body.innerHTML='';vi.restoreAllMocks();});
function registry(){const guards:Array<()=>Promise<boolean>>=[];const register:RegisterSaveGuard=fn=>{guards.push(fn);return()=>{const i=guards.indexOf(fn);if(i>=0)guards.splice(i,1);};};return{register,run:async()=>{for(const guard of [...guards])if(!await guard())return false;return true;},guards};}
const el=(id:string)=>document.querySelector(`[data-testid="${id}"]`)as HTMLInputElement;
function input(id:string,value:string){el(id).value=value;el(id).dispatchEvent(new Event('input',{bubbles:true}));flushSync();}
function click(id:string){el(id).click();flushSync();}
const draftProps=():DraftPanelProps=>({draft:{document:structuredClone(example)as Document,documentRevision:4,editSequence:9,dirty:false},selection:{elementIds:[],segmentId:'in'},data:{},preview:undefined,service:{}as EditorService,onDocumentChange:vi.fn(),onSelectionChange:vi.fn(),onPreviewData:vi.fn(),onPreviewCommand:vi.fn()});
describe('U2 sibling staged forms participate in ordered Save',()=>{
  it('flushes duration and key edits without losing one when the other replaces the document',async()=>{
    const r=registry(),changed=vi.fn(),pending=vi.fn();const initial={...draftProps(),registerSaveGuard:r.register,onPendingChange:pending};
    instances.push(mount(Harness,{target:document.body,props:{panel:Timeline,initial,changed}}));flushSync();
    expect(r.guards.length).toBeGreaterThan(0);input('u2-duration','750');input('u2-key-value','0.75');expect(pending).toHaveBeenLastCalledWith(true);
    expect(await r.run()).toBe(true);const result:Document=changed.mock.calls.at(-1)![0].next;
    expect(result.segments[0].durationMs).toBe(750);expect(result.segments[0].tracks[0].keyframes[0].value).toBe(0.75);expect(pending).toHaveBeenLastCalledWith(false);
  });
  it('rejects an invalid staged key rather than saving its prior value; action and Update drafts flush on Save',async()=>{
    const r=registry(),changed=vi.fn();const initial={...draftProps(),registerSaveGuard:r.register};instances.push(mount(Harness,{target:document.body,props:{panel:Timeline,initial,changed}}));flushSync();
    input('u2-key-value','-');expect(await r.run()).toBe(false);expect(changed).not.toHaveBeenCalled();input('u2-key-value','0.5');
    click('u2-action-add');input('u2-action-name','Jump');input('u2-update-duration','250');
    expect(await r.run()).toBe(true);const result:Document=changed.mock.calls.at(-1)![0].next;expect(result.actions.at(-1)?.name).toBe('Jump');expect(result.updateTransitions.at(-1)?.durationMs).toBe(250);
  });
  it('preserves pending field text when an earlier timeline guard replaces the same draft',async()=>{
    const r=registry(),changed=vi.fn();instances.push(mount(Combined,{target:document.body,props:{document:structuredClone(example)as Document,register:r.register,changed}}));flushSync();
    input('u2-field-default','New title');input('u2-key-value','0.5');expect(await r.run()).toBe(true);
    const result:Document=changed.mock.calls.at(-1)![0];expect(result.fields[0].default).toBe('New title');expect(result.segments[0].tracks[0].keyframes[0].value).toBe(0.5);
  });
  it.each(['fields','timeline','coded']as const)('does not approve Save after %s has unmounted',async kind=>{
    const r=registry();const base=draftProps();
    const coded:CodedPaneProps={graphic:{id:'coded',kind:'coded',name:'Coded',revision:1,warnings:[],usedInRundownItems:0},metadata:{name:'Coded',defaults:{}},detail:{id:'coded',name:'Coded',manifestId:'portable',thumbnails:[],current:'b'.repeat(64),manifestUrl:'/library/coded.json',versions:[],manifest:{id:'portable',name:'Coded'}},selection:base.selection,service:base.service,preview:undefined,onSelectionChange:vi.fn(),onCodedMetadataChange:vi.fn(),onPreviewCommand:vi.fn()};
    const component=kind==='coded'?mount(Coded,{target:document.body,props:{...coded,registerSaveGuard:r.register}}):mount(kind==='fields'?Fields:Timeline,{target:document.body,props:{...base,registerSaveGuard:r.register}});flushSync();
    const saving=r.run();await unmount(component);expect(await saving).toBe(false);expect(r.guards).toHaveLength(0);
  });
  it('cancels the remainder of an ordered timeline flush when the panel closes between child guards',async()=>{
    const r=registry(),base=draftProps();const component=mount(Timeline,{target:document.body,props:{...base,registerSaveGuard:r.register}});flushSync();input('u2-update-duration','250');
    const saving=r.run();await tick();await unmount(component);expect(await saving).toBe(false);expect(base.onDocumentChange).not.toHaveBeenCalled();
  });
  it('validates and flushes Coded name/defaults through the same Save seam, never code',async()=>{
    const r=registry(),changed=vi.fn(),pending=vi.fn();const props:CodedPaneProps={graphic:{id:'coded',kind:'coded',name:'Coded',revision:4,warnings:[],usedInRundownItems:0},metadata:{name:'Coded',defaults:{score:2}},detail:{id:'coded',name:'Coded',manifestId:'portable',thumbnails:[],current:'b'.repeat(64),manifestUrl:'/library/coded.json',versions:[],manifest:{id:'portable',name:'Coded',schema:{type:'object',properties:{score:{type:'number',default:0}}}}},selection:{elementIds:[]},service:{}as EditorService,preview:undefined,onSelectionChange:vi.fn(),onCodedMetadataChange:changed,onPreviewCommand:vi.fn()};
    instances.push(mount(Coded,{target:document.body,props:{...props,registerSaveGuard:r.register,onPendingChange:pending}}));flushSync();
    input('u2-coded-name','New name');const field=document.querySelector('[data-testid="field-score"] input')as HTMLInputElement;field.value='-';field.dispatchEvent(new Event('input',{bubbles:true}));flushSync();
    expect(r.guards.length).toBeGreaterThan(0);expect(await r.run()).toBe(false);expect(changed).not.toHaveBeenCalled();field.value='12';field.dispatchEvent(new Event('input',{bubbles:true}));flushSync();expect(await r.run()).toBe(true);expect(changed).toHaveBeenCalledWith({name:'New name',defaults:{score:12}},expect.anything());expect(props.detail.current).toBe('b'.repeat(64));
  });
});

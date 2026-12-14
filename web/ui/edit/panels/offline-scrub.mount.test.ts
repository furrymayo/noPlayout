// @vitest-environment happy-dom
import {flushSync,mount,unmount} from 'svelte';
import {afterEach,describe,expect,it,vi} from 'vitest';
import example from '../../../../fixtures/designed/contract-example/document.json';
import type {Document} from '../../../shared/designed';
import type {EditorService,TimelinePaneProps} from '../../../shared/editor-ui';
import type {EditorScrubPoint} from '../canvas/evaluation';
import {EditorWorkspace} from '../store.svelte';
import Timeline from './TimelinePane.svelte';
const mounted:ReturnType<typeof mount>[]=[];
afterEach(async()=>{for(const component of mounted.splice(0))await unmount(component);document.body.innerHTML='';});
function props():TimelinePaneProps{return{draft:{document:structuredClone(example)as Document,documentRevision:4,editSequence:9,dirty:false},selection:{elementIds:[],segmentId:'in'},service:{}as EditorService,data:{},preview:undefined,onSelectionChange:vi.fn(),onDocumentChange:vi.fn(),onPreviewData:vi.fn(),onPreviewCommand:vi.fn()};}
const point:EditorScrubPoint={documentId:example.id,documentRevision:4,editSequence:9,segmentId:'in',timeMs:125};
const el=(id:string)=>document.querySelector(`[data-testid="${id}"]`)as HTMLInputElement;
function scrub(value:string){el('u2-scrub').value=value;el('u2-scrub').dispatchEvent(new Event('input',{bubbles:true}));flushSync();}
describe('D10 canonical offline scrub-point composition',()=>{
  it('moves the offline cursor with preview off, without renderer commands or document changes',()=>{
    const p=props(),onScrubPoint=vi.fn();mounted.push(mount(Timeline,{target:document.body,props:{...p,onScrubPoint}}));flushSync();
    expect(el('u2-scrub').disabled).toBe(false);scrub('250');expect(onScrubPoint).toHaveBeenLastCalledWith({...point,timeMs:250});expect(el('u2-time').textContent).toBe('250 ms');expect(p.onPreviewCommand).not.toHaveBeenCalled();expect(p.onDocumentChange).not.toHaveBeenCalled();expect(el('u2-play').disabled).toBe(true);
  });
  it('still moves offline for stale preview identities, without sending an unauthorized seek',()=>{
    const p=props();p.preview={state:'running',sourceKind:'designed',leaseId:'lease',documentRevision:3,editSequence:9,requestId:'load',draftHash:'a'.repeat(64),paused:true,loop:false,timeMs:0};const onScrubPoint=vi.fn();
    mounted.push(mount(Timeline,{target:document.body,props:{...p,onScrubPoint}}));flushSync();scrub('100');expect(onScrubPoint).toHaveBeenCalledWith({...point,timeMs:100});expect(p.onPreviewCommand).not.toHaveBeenCalled();
  });
  it('uses the same cursor callback with a valid preview and preserves the live seek identity',()=>{
    const p=props();p.preview={state:'running',sourceKind:'designed',leaseId:'lease',documentRevision:4,editSequence:9,requestId:'load',draftHash:'a'.repeat(64),paused:true,loop:false,timeMs:0};const onScrubPoint=vi.fn();
    mounted.push(mount(Timeline,{target:document.body,props:{...p,onScrubPoint}}));flushSync();scrub('375');expect(onScrubPoint).toHaveBeenCalledWith({...point,timeMs:375});expect(p.onPreviewCommand).toHaveBeenCalledWith(expect.objectContaining({kind:'seek',segmentId:'in',timeMs:375,leaseId:'lease',documentRevision:4,editSequence:9,draftHash:'a'.repeat(64)}));
  });
  it('consumes a current parent cursor and reports segment selection at zero',()=>{
    const p=props(),onScrubPoint=vi.fn();mounted.push(mount(Timeline,{target:document.body,props:{...p,scrubPoint:point,onScrubPoint}}));flushSync();expect(el('u2-scrub').value).toBe('125');el('u2-segment-select-step-1').click();flushSync();expect(onScrubPoint).toHaveBeenLastCalledWith({...point,segmentId:'step-1',timeMs:0});expect(p.onPreviewCommand).not.toHaveBeenCalled();
  });
  it.each([{documentId:'other'},{documentRevision:3},{editSequence:8},{segmentId:'missing'},{timeMs:-1},{timeMs:Infinity},{timeMs:501}])('rejects a stale or invalid parent cursor %j',wrong=>{
    mounted.push(mount(Timeline,{target:document.body,props:{...props(),scrubPoint:{...point,...wrong},onScrubPoint:vi.fn()}}));flushSync();expect(el('u2-scrub').value).toBe('0');
  });
  it('delivers the canonical point to the real U1 workspace without dirtying the draft',async()=>{
    const document=structuredClone(example)as Document,service={documentGet:async()=>({ok:true as const,value:{id:document.id,document,revision:4}})}as unknown as EditorService;
    const editor=new EditorWorkspace(service,()=>1);await editor.select({documentId:document.id,elementIds:[]});const p=props();p.draft=editor.draft!;
    mounted.push(mount(Timeline,{target:globalThis.document.body,props:{...p,onScrubPoint:(next:EditorScrubPoint)=>editor.setScrubPoint(next)}}));flushSync();scrub('200');expect(editor.scrubPoint).toEqual({...point,editSequence:0,timeMs:200});expect(editor.draft?.dirty).toBe(false);expect(p.onDocumentChange).not.toHaveBeenCalled();editor.stopPreview();
  });
});

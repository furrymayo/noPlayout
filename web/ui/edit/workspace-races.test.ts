// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { EditorWorkspace } from './store.svelte';
import type { EditorService } from '../../shared/editor-ui';
import type { Document } from '../../shared/designed';
import type { LibraryRow, PreviewStatus } from '../../shared/editor-api';
import example from '../../../fixtures/designed/contract-example/document.json';
const ok = <T>(value:T) => ({ok:true as const,value});
const turns = async () => {for(let i=0;i<25;i++)await Promise.resolve();};
const status = (body:{documentRevision:number;editSequence:number;requestId:string}):PreviewStatus => ({...body,leaseId:'lease',sourceKind:'designed',state:'running',draftHash:'a'.repeat(64),timeMs:0,paused:true,loop:false});
function fake(){
  const h = {
    libraryList:vi.fn<EditorService['libraryList']>(async()=>ok([])),fontsList:vi.fn<EditorService['fontsList']>(async()=>ok([])),
    documentGet:vi.fn<EditorService['documentGet']>(async()=>ok({id:example.id,document:structuredClone(example) as Document,revision:2})),
    previewStart:vi.fn<EditorService['previewStart']>(async c=>ok(status(c.body))),
    previewLoad:vi.fn<EditorService['previewLoad']>(async c=>ok(status(c.body))),
    previewStop:vi.fn<EditorService['previewStop']>(async c=>ok({...status(c.body),state:'stopped'})),
    previewFrames:vi.fn<EditorService['previewFrames']>(async()=>ok({async *[Symbol.asyncIterator](){}})),
    previewSeek:vi.fn<EditorService['previewSeek']>(async c=>ok({...status(c.body),timeMs:c.body.timeMs})),
  };
  return {h,service:h as unknown as EditorService};
}
afterEach(()=>vi.useRealTimers());
describe('U1 asynchronous identity boundaries',()=>{
  it('restarts once after hide/show during acquisition, stopping the obsolete lease first',async()=>{
    vi.useFakeTimers();const f=fake();let resolve!:(v:Awaited<ReturnType<EditorService['previewStart']>>)=>void;
    f.h.previewStart.mockImplementationOnce(()=>new Promise(r=>resolve=r));
    const w=new EditorWorkspace(f.service,()=>1);await w.select({documentId:example.id,elementIds:[]});w.setVisible(true);await turns();
    w.setVisible(false);w.setVisible(true);await turns();expect(f.h.previewStart).toHaveBeenCalledOnce();
    resolve(ok({...status({documentRevision:2,editSequence:0,requestId:'obsolete'}),leaseId:'obsolete'}));await turns();
    expect(f.h.previewStop.mock.calls[0]?.[0].params.leaseId).toBe('obsolete');expect(f.h.previewStart).toHaveBeenCalledTimes(2);expect(w.preview?.leaseId).toBe('lease');w.setVisible(false);
  });
  it('reports start refusal without an invented lease, requires explicit retry and has no retry loop',async()=>{
    vi.useFakeTimers();const f=fake();f.h.previewStart.mockResolvedValueOnce({ok:false,error:{type:'about:blank',status:503,title:'Unavailable'}});
    const w=new EditorWorkspace(f.service,()=>1);await w.select({documentId:example.id,elementIds:[]});w.setVisible(true);await turns();
    expect(w.previewFailed).toBe(true);expect(w.preview).toBeUndefined();await vi.advanceTimersByTimeAsync(10000);expect(f.h.previewStart).toHaveBeenCalledOnce();
    await w.startPreview();await turns();expect(w.previewFailed).toBe(false);expect(w.preview?.state).toBe('running');w.setVisible(false);
  });
  it('serializes seeks, discards old replies, and retains only the newest pending seek',async()=>{
    vi.useFakeTimers();const f=fake();let resolve!:(v:Awaited<ReturnType<EditorService['previewSeek']>>)=>void;
    f.h.previewSeek.mockImplementationOnce(()=>new Promise(r=>resolve=r));
    const w=new EditorWorkspace(f.service,()=>1);await w.select({documentId:example.id,elementIds:[]});w.setVisible(true);await turns();
    const before=w.preview!;if(before.state!=='running')throw new Error();
    const command=(timeMs:number)=>({...before,requestId:`seek-${timeMs}`,kind:'seek' as const,segmentId:'in',timeMs});
    const first=w.command(command(10)),second=w.command(command(20)),third=w.command(command(30));expect(f.h.previewSeek).toHaveBeenCalledOnce();
    resolve(ok({...before,requestId:'seek-10',timeMs:10}));await Promise.all([first,second,third]);await turns();
    expect(f.h.previewSeek).toHaveBeenCalledTimes(2);expect(f.h.previewSeek.mock.calls[1][0].body.timeMs).toBe(30);expect(w.preview?.requestId).toBe('seek-30');w.setVisible(false);
  });
  it('does not overwrite a library event with an older same-epoch GET response',async()=>{
    const f=fake();let resolve!:(v:Awaited<ReturnType<EditorService['libraryList']>>)=>void;f.h.libraryList.mockImplementationOnce(()=>new Promise(r=>resolve=r));
    const w=new EditorWorkspace(f.service,()=>1),pending=w.refresh();
    const row:LibraryRow={kind:'designed',id:'local',documentId:example.id,name:'New',revision:4,warnings:[],usedInRundownItems:0};
    w.event({epoch:'a'.repeat(32),rev:4,kind:'editorLibrary',payload:{rows:[row]}});resolve(ok([]));await pending;expect(w.rows).toEqual([row]);
  });
});

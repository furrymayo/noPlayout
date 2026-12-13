// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { EditorWorkspace } from './store.svelte';
import type { EditorService } from '../../shared/editor-ui';
import type { Document } from '../../shared/designed';
import type { PreviewCommand, PreviewStatus } from '../../shared/editor-api';
import example from '../../../fixtures/designed/contract-example/document.json';
import { changeProperty } from './model/draft';
const ok = <T>(value: T) => ({ ok: true as const, value });
const d = () => { const doc = structuredClone(example) as Document; doc.editor = {elements:{}}; return doc; };
const turns = async () => { for (let i=0;i<10;i++) await Promise.resolve(); };
function fake() {
  const status = (c: { body: { documentRevision: number; editSequence: number; requestId: string } }): PreviewStatus => ({ ...c.body, leaseId:'lease', sourceKind:'designed', state:'running', draftHash:'a'.repeat(64), timeMs:0, paused:true, loop:false });
  const handlers = {
    libraryList: vi.fn(async () => ok([])), fontsList: vi.fn(async () => ok([])),
    documentGet: vi.fn(async () => ok({id:example.id,document:d(),revision:2})),
    documentSave: vi.fn(async (c: {body: Document}) => ok({id:c.body.id,document:c.body,revision:3})),
    previewStart: vi.fn(async (c: Parameters<EditorService['previewStart']>[0]) => ok(status(c))),
    previewLoad: vi.fn(async (c: Parameters<EditorService['previewLoad']>[0]) => ok(status(c))),
    previewRenew: vi.fn(async (c: Parameters<EditorService['previewRenew']>[0]) => ok(status(c))),
    previewStop: vi.fn(async (c: Parameters<EditorService['previewStop']>[0]) => ok({...status(c),state:'stopped'})),
    previewFrames: vi.fn(async () => ok({ async *[Symbol.asyncIterator]() { /* no fake hardware frames */ } })),
  };
  return { handlers, service: handlers as unknown as EditorService };
}
afterEach(() => vi.useRealTimers());
describe('U1 workspace lifecycle and server boundaries', () => {
  it('starts only when visible, coalesces gestures, never saves implicitly, stop on hide retains draft', async () => {
    vi.useFakeTimers(); const f=fake(), w=new EditorWorkspace(f.service,()=>1);
    await w.select({documentId:example.id,elementIds:[]}); expect(f.handlers.previewStart).not.toHaveBeenCalled();
    w.setVisible(true); await turns(); expect(f.handlers.previewStart).toHaveBeenCalledOnce();
    for(let x=1;x<=20;x++) w.change(changeProperty(w.draft!.document,'bar','x',x),{transactionId:'drag',coalesce:true});
    await vi.advanceTimersByTimeAsync(100); expect(f.handlers.previewLoad.mock.calls.at(-1)?.[0].body.document.elements.find(e=>e.id==='bar')?.transform.x).toBe(20);
    expect(f.handlers.documentSave).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(2000); expect(f.handlers.previewRenew).toHaveBeenCalled();
    w.setVisible(false); await turns(); expect(f.handlers.previewStop).toHaveBeenCalledOnce(); expect(w.draft?.dirty).toBe(true); expect(w.frame).toBeUndefined();
    const count=f.handlers.previewRenew.mock.calls.length; await vi.advanceTimersByTimeAsync(6000); expect(f.handlers.previewRenew).toHaveBeenCalledTimes(count);
  });
  it('stops a late-start lease after leaving Edit, rather than leaking an unrenewed renderer', async () => {
    let resolve!: (v: {ok:true;value:PreviewStatus}) => void;
    const f=fake(); f.handlers.previewStart.mockImplementation(() => new Promise(r=>resolve=r));
    const w=new EditorWorkspace(f.service,()=>1); await w.select({documentId:example.id,elementIds:[]}); w.setVisible(true); await turns(); w.setVisible(false);
    resolve(ok({leaseId:'late',sourceKind:'designed',documentRevision:2,editSequence:0,requestId:'late',state:'starting'})); await turns();
    expect(f.handlers.previewStop.mock.calls[0]?.[0].params.leaseId).toBe('late'); expect(w.preview).toBeUndefined();
  });
  it('rejects stale panel commands and epoch-crossing save replies, preserves newer local changes', async () => {
    const f=fake(); let epoch=1; const w=new EditorWorkspace(f.service,()=>epoch); await w.select({documentId:example.id,elementIds:[]});
    let resolve!: (v: {ok:true;value:{id:string;document:Document;revision:number}}) => void;
    f.handlers.documentSave.mockImplementation(() => new Promise(r=>resolve=r));
    const pending=w.save(); w.change(changeProperty(w.draft!.document,'bar','x',55),{transactionId:'typing'}); epoch=2;
    resolve(ok({id:example.id,document:d(),revision:3})); await pending;
    expect(w.draft?.documentRevision).toBe(2); expect(w.draft?.document.elements.find(e=>e.id==='bar')?.transform.x).toBe(55);
    await w.command({kind:'seek',leaseId:'wrong',documentRevision:2,editSequence:0,requestId:'wrong',draftHash:'a'.repeat(64),segmentId:'in',timeMs:0} as PreviewCommand);
    expect(w.frame).toBeUndefined(); w.setVisible(false);
  });
  it('leaving Edit aborts its pending picture subscription without saving the draft', async () => {
    vi.useFakeTimers(); const f=fake(), w=new EditorWorkspace(f.service,()=>1);
    await w.select({documentId:example.id,elementIds:[]}); w.setVisible(true); await turns();
    const input=(f.handlers.previewFrames.mock.calls[0] as unknown as Parameters<EditorService['previewFrames']>)[0];
    expect(input.signal?.aborted).toBe(false);
    w.setVisible(false); await turns();
    expect(input.signal?.aborted).toBe(true);
    expect(f.handlers.previewStop).toHaveBeenCalledOnce();
    expect(f.handlers.documentSave).not.toHaveBeenCalled();
  });
});

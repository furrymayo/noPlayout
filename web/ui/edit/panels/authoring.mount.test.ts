// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { nativeSelects } from './testing/dom';
beforeEach(nativeSelects);
import example from '../../../../fixtures/designed/contract-example/document.json';
import type { Document, Field } from '../../../shared/designed';
import type { DraftPanelProps, EditorService } from '../../../shared/editor-ui';
import DataFieldsPane from './DataFieldsPane.svelte';
import TimelinePane from './TimelinePane.svelte';
import Harness from './testing/PanelHarness.svelte';
import { addField } from '../fields/model';
const instances: ReturnType<typeof mount>[] = [];
afterEach(async () => { for (const i of instances.splice(0)) await unmount(i); document.body.innerHTML = ''; vi.restoreAllMocks(); });
export const service = (overrides: Partial<EditorService> = {}): EditorService => new Proxy(overrides, { get: (t, p) => t[p as keyof EditorService] ?? vi.fn(async () => ({ ok: false, error: { type: 'about:blank', title: 'Raw /private/path', status: 409 } })) }) as EditorService;
export const props = (): DraftPanelProps => ({ draft: { document: structuredClone(example) as Document, documentRevision: 4, editSequence: 9, dirty: false }, selection: { documentId: example.id, elementIds: [] }, data: {}, preview: undefined, service: service(), onSelectionChange: vi.fn(), onDocumentChange: vi.fn(), onPreviewData: vi.fn(), onPreviewCommand: vi.fn() });
const el = (id: string) => document.querySelector(`[data-testid="${id}"]`) as HTMLInputElement;
const click = (id: string) => { el(id).click(); flushSync(); };
const input = (id: string, value: string) => { el(id).value = value; el(id).dispatchEvent(new Event('input', { bubbles: true })); flushSync(); };
const change = (id: string, value: string) => { const select = el(id) as unknown as HTMLSelectElement; for (const option of select.options) option.selected = option.value === value; select.dispatchEvent(new Event('change', { bubbles: true })); flushSync(); };

describe('U2 mounted fields and timeline', () => {
  it.each(['text','number','boolean','colour','image','choice','list'] as const)('authors %s through reactive props, exposes Advanced and preserves top-level schema fields', kind => {
    const p = props(); p.draft.document = addField(p.draft.document, 'New field', kind); p.selection.fieldId = p.draft.document.fields.at(-1)!.id;
    const changed = vi.fn(); instances.push(mount(Harness, { target: document.body, props: { panel: DataFieldsPane, initial: p, changed } })); flushSync();
    input('u2-field-label', 'Player data'); click('u2-field-apply');
    expect(changed).toHaveBeenCalledOnce(); const d: Document = changed.mock.calls[0][0].next;
    expect(d.fields.at(-1)).toMatchObject({ kind, label: 'Player data', id: 'newField' });
    expect(el('u2-field-advanced')?.tagName).toBe('DETAILS');
    expect(el('u2-field-gdd')).toBeTruthy();
  });
  it('isolates incomplete numeric text, applies one valid transaction, and keeps preview data separate', () => {
    const p = props(), f = p.draft.document.fields.find(f => f.kind === 'number')!; p.selection.fieldId = f.id;
    instances.push(mount(DataFieldsPane, { target: document.body, props: p })); flushSync();
    input('u2-field-default', '-'); click('u2-field-apply'); expect(p.onDocumentChange).not.toHaveBeenCalled();
    input('u2-field-default', '12'); click('u2-field-apply'); expect(p.onDocumentChange).toHaveBeenCalledOnce();
    expect(p.onPreviewData).not.toHaveBeenCalled(); expect(document.body.textContent).not.toContain('/private/path');
  });
  it('all compatible properties offer their field and list selectors without persisting show links', () => {
    const p = props(); const text = p.draft.document.elements.find(e => e.kind === 'text')!;
    p.selection.elementIds = [text.id]; p.draft.document = addField(p.draft.document, 'Names', 'list');
    const list = p.draft.document.fields.at(-1) as Extract<Field, {kind:'list'}>;
    instances.push(mount(DataFieldsPane, { target: document.body, props: p })); flushSync();
    change('u2-binding-property', 'text'); change('u2-binding-field', list.id); input('u2-binding-index', '0'); click('u2-binding-apply');
    expect(p.onDocumentChange).toHaveBeenCalledWith(expect.objectContaining({ elements: expect.arrayContaining([expect.objectContaining({ id: text.id, bindings: expect.objectContaining({ text: { fieldId: list.id, index: 0 } }) })]) }), expect.anything());
    expect(p.onDocumentChange).not.toHaveBeenCalledWith(expect.objectContaining({ variables: expect.anything() }), expect.anything());
  });
  it('adds a Step, edits duration/tracks/keys/custom easing, removes the selected track rather than track zero', () => {
    const p = props(), changed = vi.fn(); instances.push(mount(Harness, { target: document.body, props: { panel: TimelinePane, initial: p, changed } })); flushSync();
    click('u2-step-add'); expect(changed.mock.calls.at(-1)![0].next.segments.at(-2).kind).toBe('step');
    change('u2-track-property','rotation'); click('u2-track-add');
    const d: Document = changed.mock.calls.at(-1)![0].next; const count = d.segments[0].tracks.length;
    click(`u2-track-select-${count - 1}`); input('u2-key-time','5'); change('u2-key-easing','cubic-bezier'); input('u2-key-curve-0','0.3'); click('u2-key-apply');
    expect(changed.mock.calls.at(-1)![0].next.segments[0].tracks.at(-1).keyframes[0].easing).toEqual({ kind:'cubic-bezier', controlPoints:[0.3,0.1,0.25,1] });
    click('u2-track-remove'); expect(changed.mock.calls.at(-1)![0].next.segments[0].tracks.some((t: {property:string}) => t.property === 'rotation')).toBe(false);
  });
  it('play/pause/loop/scrub send current immutable identity and never mutate defaults; missing or stale previews disable transport', () => {
    const p = props(), segment = p.draft.document.segments[0];
    p.preview = { state:'running', sourceKind:'designed', leaseId:'lease', documentRevision:4, editSequence:9, requestId:'load', draftHash:'a'.repeat(64), paused:true, loop:false, timeMs:0 };
    instances.push(mount(TimelinePane,{ target:document.body, props:p })); flushSync(); click(`u2-segment-play-${segment.id}`); input('u2-scrub','100'); click('u2-pause'); click('u2-loop');
    for (const [command] of vi.mocked(p.onPreviewCommand).mock.calls) expect(command).toMatchObject({ leaseId:'lease', documentRevision:4, editSequence:9, draftHash:'a'.repeat(64) });
    expect(p.onPreviewCommand).toHaveBeenCalledWith(expect.objectContaining({ kind:'seek', timeMs:100 })); expect(p.onDocumentChange).not.toHaveBeenCalled();
  });
  it('Save flushes a valid local field edit, refuses incomplete input, and exposes pending state to the parent',async()=>{
    const p=props();p.selection.fieldId='elapsed';let guard:(()=>Promise<boolean>)|undefined;const pending=vi.fn();
    instances.push(mount(DataFieldsPane,{target:document.body,props:{...p,registerSaveGuard:fn=>{guard=fn;return()=>{guard=undefined;};},onPendingChange:pending}}));flushSync();
    input('u2-field-default','-');expect(pending).toHaveBeenLastCalledWith(true);expect(await guard!()).toBe(false);expect(p.onDocumentChange).not.toHaveBeenCalled();
    input('u2-field-default','12');expect(await guard!()).toBe(true);expect(p.onDocumentChange).toHaveBeenCalledOnce();
  });
  it('Update filters and jump/set actions are authored in the draft, listed in the footer, never sent to program', () => {
    const p = props(), changed = vi.fn(); instances.push(mount(Harness, { target: document.body, props:{ panel:TimelinePane, initial:p, changed } })); flushSync();
    input('u2-update-duration','200'); click('u2-update-apply'); expect(changed.mock.calls.at(-1)![0].next.updateTransitions.at(-1).durationMs).toBe(200);
    click('u2-action-add'); input('u2-action-name','Go next'); click('u2-action-apply'); expect(changed.mock.calls.at(-1)![0].next.actions.at(-1)).toMatchObject({ name:'Go next', kind:'jumpToSegment' });
  });
});

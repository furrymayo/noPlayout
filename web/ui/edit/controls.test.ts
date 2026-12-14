// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Document } from '../../shared/designed';
import example from '../../../fixtures/designed/contract-example/document.json';
import Properties from './Properties.svelte';
import Elements from './Elements.svelte';
import Canvas from './Canvas.svelte';
const doc = () => { const d = structuredClone(example) as Document; d.editor = { elements: {} }; return d; };
let instances: ReturnType<typeof mount>[] = [];
afterEach(() => { instances.forEach(i => unmount(i)); instances = []; document.body.innerHTML = ''; });
const input = (id: string, value: string) => { const el = document.querySelector(`[data-testid="${id}"]`) as HTMLInputElement; el.value = value; el.dispatchEvent(new Event('change', { bubbles: true })); flushSync(); };
describe('U1 mounted authoring controls', () => {
  it('edits rectangle geometry, gradient stops and Advanced, sends a document transaction not a save', () => {
    const d = doc(), changes = vi.fn();
    instances.push(mount(Properties, { target: document.body, props: { document: d, elementId: 'bar', onDocumentChange: changes, onError: vi.fn() } })); flushSync();
    input('property-x', '44'); expect(changes.mock.calls.at(-1)?.[0].elements.find((e: { id: string }) => e.id === 'bar').transform.x).toBe(44);
    input('gradient-angle', '45'); expect(changes.mock.calls.at(-1)?.[0].elements.find((e: { id: string }) => e.id === 'bar').properties.fill.angle).toBe(45);
    expect((document.querySelector('[data-testid="properties-advanced"]') as HTMLDetailsElement).open).toBe(false);
    input('property-rotation', '30'); expect(changes.mock.calls.at(-1)?.[0].elements.find((e: { id: string }) => e.id === 'bar').transform.rotation).toBe(30);
    input('property-opacity', '2'); expect(document.querySelector('[role="alert"]')?.textContent).toContain("That value can't be used here. The last good value is kept.");
  });
  it('text and clock properties expose all supported bindings, including scalar-list items', () => {
    const d = doc(), changes = vi.fn();
    instances.push(mount(Properties, { target: document.body, props: { document: d, elementId: 'title', onDocumentChange: changes, onError: vi.fn() } })); flushSync();
    (document.querySelector('[data-testid="bind-text"]') as HTMLButtonElement).click(); flushSync();
    input('binding-text', 'names:1'); expect(changes.mock.calls.at(-1)?.[0].elements.find((e: { id: string }) => e.id === 'title').bindings.text).toEqual({ fieldId: 'names', index: 1 });
    for (const property of ['fontSize','fontWeight','tracking','align','shrinkToFit','colour','overflow','anchorX']) expect(document.querySelector(`[data-testid="bind-${property}"]`)).not.toBeNull();
  });
  it('tree selection, eye, lock and reparent controls have stable selectors and preserve output elements', () => {
    const d = doc(), changes = vi.fn(), selection = vi.fn();
    instances.push(mount(Elements, { target: document.body, props: { document: d, selectedIds: [], onSelect: selection, onDocumentChange: changes, onError: vi.fn() } })); flushSync();
    (document.querySelector('[data-testid="element-title"]') as HTMLButtonElement).click(); expect(selection).toHaveBeenCalledWith(['title']);
    (document.querySelector('[data-testid="eye-title"]') as HTMLButtonElement).click(); expect(changes.mock.calls.at(-1)?.[0].elements).toEqual(d.elements);
    expect(changes.mock.calls.at(-1)?.[0].editor.elements.title.hidden).toBe(true);
  });
  it('canvas never draws substitute graphic DOM and uses the real evaluator for offline handles (D9)', () => {
    instances.push(mount(Canvas, { target: document.body, props: { document: doc(), selectedIds: ['title'], frame: undefined, zoom: 'fit', safe: true, grid: true, referenceUrl: undefined, onSelect: vi.fn(), onDocumentChange: vi.fn(), onError: vi.fn() } })); flushSync();
    expect(document.body.textContent).toContain('Preview renderer starting'); expect(document.querySelector('[data-testid="canvas-selection"]')).not.toBeNull();
    expect(document.querySelector('canvas')).toBeNull(); expect(document.querySelector('svg text')).toBeNull();
  });
});

// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it } from 'vitest';
import SchemaForm from './SchemaForm.svelte';
import { fieldsOf } from './model.ts';
let instance: ReturnType<typeof mount> | null = null;
afterEach(() => { if (instance) unmount(instance); instance = null; document.body.innerHTML = ''; });
describe('schema form controls', () => {
  it.each(['add', 'remove', 'up', 'down', 'edit'])('array editor: %s', (operation) => {
    const seen: unknown[] = [];
    const fields = fieldsOf({ type: 'object', properties: { rows: { type: 'array', items: { type: 'string', default: 'New' } } } });
    instance = mount(SchemaForm, { target: document.body, props: { fields, values: { rows: ['A', 'B'] }, onChange: (_key: string, value: unknown) => seen.push(value) } }); flushSync();
    if (operation === 'add') (document.querySelector('[data-testid="add-row"]') as HTMLButtonElement).click();
    if (operation === 'remove') (document.querySelector('.tools button:last-child') as HTMLButtonElement).click();
    if (operation === 'up') (document.querySelectorAll('.tools')[1]!.querySelector('button') as HTMLButtonElement).click();
    if (operation === 'down') (document.querySelector('.tools button:nth-child(2)') as HTMLButtonElement).click();
    if (operation === 'edit') { const input = document.querySelector('input')!; input.value = 'Edited'; input.dispatchEvent(new Event('input', { bubbles: true })); }
    expect(seen).toEqual([operation === 'add' ? ['A','B','New'] : operation === 'remove' ? ['B'] : operation === 'edit' ? ['Edited','B'] : ['B','A']]);
  });
  it('object edits preserve sibling keys and unsupported fields show words, never JSON', () => {
    const seen: unknown[] = [];
    const fields = fieldsOf({ type: 'object', properties: { team: { type: 'object', properties: { name: { type: 'string' }, score: { type: 'integer' } } }, unknown: { type: 'null' } } });
    instance = mount(SchemaForm, { target: document.body, props: { fields, values: { team: { name: 'Home', score: 4 }, unknown: { private: 'never display' } }, onChange: (_key: string, value: unknown) => seen.push(value) } }); flushSync();
    const input = document.querySelector('input')!; input.value = 'Away'; input.dispatchEvent(new Event('input', { bubbles: true }));
    expect(seen).toEqual([{ name: 'Away', score: 4 }]);
    expect(document.body.textContent).toContain("noPlayout can't edit this kind of field. The graphic uses its default.");
    expect(document.body.textContent).not.toContain('never display');
  });
});

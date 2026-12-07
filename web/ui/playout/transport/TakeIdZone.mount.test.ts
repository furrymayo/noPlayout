// @vitest-environment happy-dom
// ADR-H: the Take ID zone mounted in each of the tokens' five states.
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it } from 'vitest';
import { digit, enter, initial, lookupFrom, space, unknownNumber, view } from './takeid-entry.ts';
import TakeIdZone from './TakeIdZone.svelte';

const lookup = lookupFrom([{ id: 'c', takeId: 21, name: 'Shooting splits' }]);
let instance: ReturnType<typeof mount> | null = null;

function show(v: ReturnType<typeof view>) {
  document.body.innerHTML = '';
  instance = mount(TakeIdZone, { target: document.body, props: { view: v } });
  flushSync();
  const q = (id: string) => document.querySelector(`[data-testid="${id}"]`)?.textContent?.trim() ?? '';
  return {
    tone: document.querySelector('[data-testid="takeid-zone"]')?.getAttribute('data-tone'),
    box: q('takeid-box'),
    status: q('takeid-status'),
    name: q('takeid-name'),
    hint: q('takeid-hint'),
  };
}

afterEach(() => {
  if (instance) unmount(instance);
  instance = null;
});

describe('TakeIdZone', () => {
  it('empty', () => {
    expect(show(view(initial(), lookup))).toEqual({
      tone: 'empty',
      box: '#',
      status: 'Type a number',
      name: '',
      hint: 'Enter cues it on Preview',
    });
    expect(document.body.textContent).toContain('CUE BY TAKE ID');
  });

  it('typing', () => {
    const s = digit(digit(initial(), 2, lookup).state, 1, lookup).state;
    expect(show(view(s, lookup))).toEqual({
      tone: 'pending',
      box: '21',
      status: 'Typed 21 · not cued',
      name: 'Shooting splits',
      hint: 'Enter cues · Esc clears',
    });
  });

  it('space pressed while typing', () => {
    const s = space(digit(digit(initial(), 2, lookup).state, 1, lookup).state).state;
    expect(show(view(s, lookup)).hint).toBe('Space ignored: Enter first');
  });

  it('just cued: the ✓ is drawn in green', () => {
    const s = enter(digit(digit(initial(), 2, lookup).state, 1, lookup).state, lookup).state;
    const r = show(view(s, lookup));
    expect(r).toMatchObject({ tone: 'cued', box: '#', name: 'Shooting splits', hint: 'Space takes it' });
    expect(r.status.replace(/\s+/g, ' ')).toBe('✓ 21 cued');
    expect(document.querySelector('.check')?.textContent).toBe('✓');
  });

  it('unknown number: red with the "!" glyph', () => {
    const r = show(view(unknownNumber(47), lookup));
    expect(r).toMatchObject({ tone: 'error', box: '47', name: 'Nothing was cued', hint: 'Esc clears' });
    expect(r.status.replace(/\s+/g, ' ')).toBe('! No item 47');
    expect(document.querySelector('.light.error')).not.toBeNull();
  });
});

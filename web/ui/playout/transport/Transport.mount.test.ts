// @vitest-environment happy-dom
// ADR-H: the transport bar mounted: every key's label, key cap, sub-line and enabled state
// from a `TransportModel`; clicks reach the callbacks; D-054: no press opens a dialog.
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { resetUi, ui } from '../../lib/ui.svelte.ts';
import { playout as W } from '../../wording/playout.ts';
import type { TransportModel } from './derive.ts';
import { initial, lookupFrom, view } from './takeid-entry.ts';
import Transport from './Transport.svelte';

const model = (over: Partial<TransportModel> = {}): TransportModel => ({
  selected: null,
  take: { label: 'TAKE', key: 'Space', sub: 'Cued · 12 L3 · #11 Carter', disabled: false },
  nextStep: { label: 'NEXT STEP', key: '→', sub: '1-step graphics on air', disabled: true },
  takeAndAdvance: { label: 'TAKE & ADVANCE', key: '⇧Space', sub: 'then cues 13 Stat card ↓', disabled: false },
  out: { label: 'OUT', key: 'Esc', sub: '14 Ticker · animated', disabled: false },
  actTarget: null,
  next: null,
  target: { line1: '12 L3 · #11 Carter → Main · Layer 3', line2: 'Layer 3 is empty: nothing will be replaced' },
  clearLayer: { label: 'CLEAR LAYER', key: null, sub: 'Layer 3 · cut', disabled: false },
  clearAll: { label: 'CLEAR ALL', key: '⇧Esc', sub: 'all layers · cut', disabled: false },
  ...over,
});

let instance: ReturnType<typeof mount> | null = null;
let pressed: string[] = [];

function show(m: TransportModel, typing = false) {
  document.body.innerHTML = '';
  pressed = [];
  instance = mount(Transport, {
    target: document.body,
    props: {
      model: m,
      zone: view(initial(), lookupFrom([])),
      typing,
      ontake: () => pressed.push('take'),
      onnextstep: () => pressed.push('nextStep'),
      ontakeandadvance: () => pressed.push('takeAndAdvance'),
      onout: () => pressed.push('out'),
      onclearlayer: () => pressed.push('clearLayer'),
      onclearall: () => pressed.push('clearAll'),
    },
  });
  flushSync();
}

const key = (id: string) => document.querySelector(`[data-testid="key-${id}"]`) as HTMLButtonElement;
const text = (id: string) => document.querySelector(`[data-testid="${id}"]`)?.textContent?.replace(/\s+/g, ' ').trim();

beforeEach(() => resetUi());
afterEach(() => {
  if (instance) unmount(instance);
  instance = null;
});

describe('Transport', () => {
  it('shows the mockup p.6 bar', () => {
    show(model());
    expect(text('key-take')).toBe('TAKE Space Cued · 12 L3 · #11 Carter');
    expect(text('key-next-step')).toBe('NEXT STEP → 1-step graphics on air');
    expect(key('next-step').disabled).toBe(true);
    expect(text('key-take-and-advance')).toBe('TAKE & ADVANCE ⇧Space then cues 13 Stat card ↓');
    expect(text('key-out')).toBe('OUT Esc 14 Ticker · animated');
    expect(text('target')).toBe('TARGET 12 L3 · #11 Carter → Main · Layer 3 Layer 3 is empty: nothing will be replaced');
    expect(text('key-clear-layer')).toBe('CLEAR LAYER Layer 3 · cut');
    expect(text('key-clear-all')).toBe('CLEAR ALL ⇧Esc all layers · cut');
    expect(document.body.textContent).toContain('CUE BY TAKE ID');
  });

  it('disabled keys do not fire; enabled ones do, and none opens a dialog (D-054)', () => {
    show(model());
    for (const id of ['take', 'next-step', 'take-and-advance', 'out', 'clear-layer', 'clear-all']) key(id).click();
    flushSync();
    expect(pressed).toEqual(['take', 'takeAndAdvance', 'out', 'clearLayer', 'clearAll']);
    expect(ui.dialogs.length).toBe(0);
    expect(ui.modals).toBe(0);
  });

  it('nothing cued: TAKE disabled with "Nothing cued"', () => {
    show(model({ take: { label: 'TAKE', key: 'Space', sub: 'Nothing cued', disabled: true } }));
    expect(key('take').disabled).toBe(true);
    expect(text('sub-take')).toBe('Nothing cued');
  });

  it('R13 paused glyph is rendered from the wording table, not an inline literal', () => {
    const wording = W as unknown as Record<string, string>;
    const original = wording.HOTKEYS_ICON;
    wording.HOTKEYS_ICON = 'keyboard-probe';
    try { show(model(), true); expect(text('hotkeys-paused')).toBe('keyboard-probe Hotkeys paused while typing'); }
    finally { if (original === undefined) delete wording.HOTKEYS_ICON; else wording.HOTKEYS_ICON = original; }
  });
  it('"Hotkeys paused while typing" only while a field has focus', () => {
    show(model());
    expect(document.querySelector('[data-testid="hotkeys-paused"]')).toBeNull();
    show(model(), true);
    expect(text('hotkeys-paused')).toBe('⌨ Hotkeys paused while typing');
  });
});

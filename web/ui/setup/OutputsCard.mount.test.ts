// @vitest-environment happy-dom
// ADR 0134 / ADR-H: the outputs card and the runtime box mounted under happy-dom: NDI® on the
// first card only, the source name placeholder following the channel name, the Separate mode's
// two exact names and FILL type, the "Waits for the NDI Runtime" line, inline errors by
// pointer, patches emitted per control; the runtime box's two states.
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { defaultSettings, twoChannels } from '../settings/fixtures.ts';
import OutputsCard, { type NdiPatch } from './OutputsCard.svelte';
import RuntimeBox from './RuntimeBox.svelte';

let instance: ReturnType<typeof mount> | null = null;
const text = () => document.body.textContent ?? '';
const q = <T extends Element>(sel: string) => document.body.querySelector<T>(sel);

beforeEach(() => {
  document.body.innerHTML = '';
});
afterEach(() => {
  if (instance) unmount(instance);
  instance = null;
});

describe('OutputsCard', () => {
  it('names NDI® on the first card only and follows the channel name in the placeholder', () => {
    const doc = twoChannels();
    const patches: NdiPatch[] = [];
    instance = mount(OutputsCard, { target: document.body, props: { channel: doc.channels[0]!, index: 0, first: true, onpatch: (p) => patches.push(p) } });
    flushSync();
    expect(text()).toContain('NDI® output');
    expect(q<HTMLInputElement>('input[type=text]')!.placeholder).toBe('NOPLAYOUT Main');
    expect(q<HTMLInputElement>('input[type=text]')!.value).toBe('NOPLAYOUT Main');
    expect(text()).toContain('Fill type: Unshaped (straight)');
    expect(text()).not.toContain('Waits for the NDI Runtime');
    unmount(instance);
    instance = mount(OutputsCard, { target: document.body, props: { channel: doc.channels[1]!, index: 1, first: false, onpatch: () => {} } });
    flushSync();
    expect(text()).toContain('NDI output');
    expect(text()).not.toContain('NDI® output');
  });
  it('Separate Fill & Key shows the two exact names and the FILL type with Shaped as default', () => {
    const doc = twoChannels();
    instance = mount(OutputsCard, { target: document.body, props: { channel: doc.channels[1]!, index: 1, onpatch: () => {} } });
    flushSync();
    expect(q('[data-testid=separate-names]')!.textContent).toBe('NOPLAYOUT Video Board FILL · NOPLAYOUT Video Board KEY');
    expect(text()).toContain('FILL type');
    expect(text()).toContain('Shaped (premultiplied) · default for Separate');
    expect(text()).toContain("Confirm on your switcher: if the graphic's edges look dark or haloed, pick Unshaped.");
    const fills = document.body.querySelectorAll<HTMLInputElement>('input[name="fill-2"]');
    expect(fills[0]!.checked).toBe(true);
  });
  it('emits one patch per control and shows errors by pointer', () => {
    const doc = defaultSettings();
    const patches: NdiPatch[] = [];
    instance = mount(OutputsCard, {
      target: document.body,
      props: {
        channel: doc.channels[0]!,
        index: 0,
        runtimeMissing: true,
        errors: [{ path: '/channels/0/ndi/sourceName', message: 'Another channel already uses this name.' }],
        onpatch: (p) => patches.push(p),
      },
    });
    flushSync();
    expect(q('[data-testid=waits-for-runtime]')!.textContent).toBe('▲ Waits for the NDI Runtime · settings below are kept');
    expect(q('[data-testid=source-name-error]')!.textContent).toBe('Another channel already uses this name.');
    const name = q<HTMLInputElement>('input[type=text]')!;
    name.value = 'BOARD';
    name.dispatchEvent(new Event('input', { bubbles: true }));
    document.body.querySelectorAll<HTMLInputElement>('input[name="mode-1"]')[1]!.click();
    q<HTMLInputElement>('input[type=checkbox]')!.click();
    flushSync();
    expect(patches).toEqual([{ sourceName: 'BOARD' }, { mode: 'separate' }, { enabled: false }]);
  });
  it('a channel with NDI off shows the enabled error and no controls', () => {
    const doc = defaultSettings();
    doc.channels[0]!.ndi.enabled = false;
    instance = mount(OutputsCard, {
      target: document.body,
      props: { channel: doc.channels[0]!, index: 0, errors: [{ path: '/channels/0/ndi/enabled', message: 'Turn on at least one output for Main' }], onpatch: () => {} },
    });
    flushSync();
    expect(q('[data-testid=enabled-error]')!.textContent).toBe('Turn on at least one output for Main');
    expect(q('input[type=text]')).toBeNull();
  });
});

describe('RuntimeBox', () => {
  const missing = { state: 'missing' as const, version: null, searched: [], detail: null, install_url: 'https://ndi.video/x' };
  it('missing: the §1.5 text split into headline and body, with both buttons', async () => {
    let checks = 0;
    instance = mount(RuntimeBox, { target: document.body, props: { notice: 'missing', missing, foundText: 'x', checkAgain: async () => void checks++ } });
    flushSync();
    const box = q('[data-testid=runtime-missing]')!;
    expect(box.querySelector('.headline')!.textContent).toBe("The NDI® Runtime isn't installed, so your channels have no output yet.");
    expect(box.textContent).toContain("Graphics still play in noPlayout; nothing leaves this computer until it's installed. noPlayout doesn't include it.");
    const buttons = [...box.querySelectorAll('button')].map((b) => b.textContent);
    expect(buttons).toEqual(['Get NDI Runtime from ndi.video ↗', 'Check again']);
    box.querySelectorAll('button')[1]!.click();
    await new Promise((r) => setTimeout(r, 0));
    expect(checks).toBe(1);
  });
  it('found: the neutral line, no buttons; null: nothing', () => {
    instance = mount(RuntimeBox, { target: document.body, props: { notice: 'found', missing: null, foundText: 'NDI® Runtime found. Main will send when you finish.', checkAgain: async () => {} } });
    flushSync();
    expect(q('[data-testid=runtime-found]')!.textContent).toContain('NDI® Runtime found. Main will send when you finish.');
    expect(q('button')).toBeNull();
    unmount(instance);
    instance = mount(RuntimeBox, { target: document.body, props: { notice: null, missing: null, foundText: 'x', checkAgain: async () => {} } });
    flushSync();
    expect(text().trim()).toBe('');
  });
});

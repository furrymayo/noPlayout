// @vitest-environment happy-dom
// ADR-H: the restore prompt mounted: lists "Main · 10 Scorebug · step 1, 14 Ticker", a
// not-running channel's note, Enter = Restore (D-007), Start clear is one click, Esc does not
// dismiss it, and it gates hotkeys like a dialog while up.
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import type { RestoreOffer } from '../lib/types.ts';
import { resetUi, ui } from '../lib/ui.svelte.ts';
import RestorePrompt from './RestorePrompt.svelte';

const offer: RestoreOffer = {
  channels: [
    {
      channel: '1',
      running: true,
      instances: [
        { layer: 1, instanceId: 'a', label: '10 Scorebug', itemId: 'i1', takeId: 10, step: 1, graphicName: 'Scorebug' },
        { layer: 5, instanceId: 'b', label: '14 Ticker', itemId: 'i2', takeId: 14, step: null, graphicName: 'Ticker' },
        { layer: 7, instanceId: 'c', label: 'API: Basketball – Scorebug', step: 0, graphicName: 'Basketball – Scorebug' },
      ],
    },
    { channel: '2', running: false, note: "Video Board isn't running, so its graphics can't come back.", instances: [] },
  ],
};

let instance: ReturnType<typeof mount> | null = null;
let answers: boolean[] = [];

function show() {
  document.body.innerHTML = '';
  answers = [];
  instance = mount(RestorePrompt, {
    target: document.body,
    props: { offer, channelName: (id) => (id === '1' ? 'Main' : 'Video Board'), onanswer: (a) => { answers.push(a); } },
  });
  flushSync();
}

const rows = () =>
  [...document.querySelectorAll('[data-testid="restore-row"]')].map((r) =>
    [...r.querySelectorAll('td')]
      .map((td) => td.textContent?.replace(/\s+/g, ' ').trim())
      .filter(Boolean)
      .join(' '),
  );

beforeEach(() => resetUi());
afterEach(() => {
  if (instance) unmount(instance);
  instance = null;
});

describe('RestorePrompt', () => {
  it('lists the items with their steps and the channel note', () => {
    show();
    expect(document.body.textContent).toContain('Graphics were on air when noPlayout closed. Restore them?');
    expect(rows()).toEqual(['Main 10 Scorebug · step 1', 'Main 14 Ticker', 'Main API: Basketball – Scorebug · step 0']);
    expect(document.querySelector('[data-testid="restore-note"]')?.textContent).toContain("Video Board isn't running");
    expect(document.body.textContent).toContain('The rundown and its data are restored either way.');
  });

  it('Enter = Restore; it answers once', () => {
    show();
    const dialog = document.querySelector('[data-testid="restore-prompt"]') as HTMLElement;
    dialog.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
    dialog.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
    expect(answers).toEqual([true]);
  });

  it('Start clear is one click', () => {
    show();
    (document.querySelector('[data-testid="restore-start-clear"]') as HTMLButtonElement).click();
    expect(answers).toEqual([false]);
  });

  it('Esc does not dismiss it, and it holds the modal count while up', () => {
    show();
    expect(ui.modals).toBe(1);
    const dialog = document.querySelector('[data-testid="restore-prompt"]') as HTMLElement;
    dialog.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    expect(answers).toEqual([]);
    expect(document.querySelector('[data-testid="restore-prompt"]')).not.toBeNull();
    unmount(instance!);
    instance = null;
    expect(ui.modals).toBe(0);
  });
});

import { beforeEach, describe, expect, it } from 'vitest';
import { ApiError } from '../lib/api.ts';
import { resetUi, ui } from '../lib/ui.svelte.ts';
import { report } from './actions.ts';
beforeEach(resetUi);
describe('Playout error boundaries', () => {
  it('never shows exception internals to the operator', () => {
    report(new Error('/private/internal/path: {"debug":true}'));
    expect(ui.toasts).toHaveLength(1);
    expect(ui.toasts[0]!.text).not.toMatch(/private|debug|Error:/);
  });
  it('silently drops responses from a retired engine generation', () => {
    report(new ApiError({ route: 'itemCue', status: 0, title: 'stale', kind: 'stale' }));
    expect(ui.toasts).toEqual([]);
  });
});

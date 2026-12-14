// D64-01…62 inventory; engine-owned D64-63…67 arrive as existing Health row text.
import { expect, it } from 'vitest';
import { mediaW as W } from './media.ts';
function render(table: Record<string, unknown>): Record<string, unknown> {
  return Object.fromEntries(Object.entries(table).map(([key, value]) => [key, typeof value === 'function'
    ? value(...Array.from({ length: value.length }, (_, n) => `{${n + 1}}`))
    : value && typeof value === 'object' ? render(value as Record<string, unknown>) : value]));
}
it('web image wording inventory', () => { expect(render(W)).toMatchSnapshot(); });
it.each([1, 2])('web image real plurals (%s)', n => {
  expect([W.CHECKING_ALL(n), W.CHECKED_SAVED(n), W.OPEN_SAVED(n), W.OPEN_NOT_SAVED(n, n), W.OPEN_CHANGED(n)]).toMatchSnapshot();
});

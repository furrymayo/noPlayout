import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { playout } from '../wording/playout.ts';
it('R13 wording inventory keeps the import busy message now in use, not unused undo/redo messages', () => {
  expect(playout.IMPORTING('graphic.zip')).toBe('Importing graphic.zip…');
  for (const key of ['UNDONE', 'REDONE']) expect(Object.hasOwn(playout, key)).toBe(false);
});
it('R14 U1 status describes the integrated routes, not pending engine placeholders', () => {
  const status = readFileSync(new URL('../../../STATUS.md', import.meta.url), 'utf8');
  const u1 = status.split('**U1 (')[1]!.split('**U3 (')[0]!;
  expect(u1).not.toContain('hidden while'); expect(u1).not.toContain('TODO(M4-U0-engine)');
  expect(u1).toContain('Renumber preview');
});

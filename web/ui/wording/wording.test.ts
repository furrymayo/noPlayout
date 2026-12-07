// ADR 0131 (ADR-I): every on-screen string of the shell, listed for Usopp's wording card.
// The snapshot (`__snapshots__/wording.test.ts.snap`) is the review artefact; a changed string
// changes the snapshot on purpose (`vitest -u`).
import { describe, expect, it } from 'vitest';
import { errors } from './errors.ts';
import { playout } from './playout.ts';
import { shell } from './shell.ts';
import { takeid } from './takeid.ts';

/** Functions are listed with placeholder arguments so the shape of the sentence is reviewed. */
function render(table: Record<string, unknown>): Record<string, string> {
  const out: Record<string, string> = {};
  for (const [key, value] of Object.entries(table)) {
    if (typeof value === 'function') {
      const args: unknown[] = key === 'ON_AIR_COUNT' ? [2, ['{channel}', '{channel}']] : ['{a}', '{b}', '{c}'].slice(0, value.length);
      out[key] = String((value as (...a: unknown[]) => string)(...args));
    } else {
      out[key] = String(value);
    }
  }
  return out;
}

describe('wording', () => {
  it('shell', () => {
    expect(render(shell)).toMatchSnapshot();
  });
  it('errors', () => {
    expect(render(errors)).toMatchSnapshot();
  });
  it('playout (U1)', () => {
    expect(render(playout)).toMatchSnapshot();
  });
  it('takeid (U1)', () => {
    expect(render(takeid)).toMatchSnapshot();
  });
  it('no developer artefacts: no JSON, paths or status codes in any string', () => {
    for (const text of [
      ...Object.values(render(shell)),
      ...Object.values(render(errors)),
      ...Object.values(render(playout)),
      ...Object.values(render(takeid)),
    ]) {
      expect(text).not.toMatch(/\{"|\/Users\/|\b[45]\d\d\b/);
    }
  });
});

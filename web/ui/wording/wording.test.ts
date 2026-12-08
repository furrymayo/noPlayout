// ADR 0131 (ADR-I): every on-screen string of the shell, listed for Usopp's wording card.
// The snapshot (`__snapshots__/wording.test.ts.snap`) is the review artefact; a changed string
// changes the snapshot on purpose (`vitest -u`).
import { describe, expect, it } from 'vitest';
import { variablesW } from './variables.ts';
import { datasourcesW } from './datasources.ts';
import { errors } from './errors.ts';
import { playout } from './playout.ts';
import { shell } from './shell.ts';
import { takeid } from './takeid.ts';

/** Functions are listed with placeholder arguments so the shape of the sentence is reviewed. */
function render(table: Record<string, unknown>): Record<string, string> {
  const out: Record<string, string> = {};
  for (const [key, value] of Object.entries(table)) {
    if (typeof value === 'function') {
      const args: unknown[] = key === 'DELETED_FIELDS' ? ['{name}', ['{field}', '{field}']] : key === 'ON_AIR_COUNT' ? [2, ['{channel}', '{channel}']] : ['{a}', '{b}', '{c}', '{d}'].slice(0, value.length);
      out[key] = String((value as (...a: unknown[]) => string)(...args));
    } else {
      out[key] = String(value);
    }
  }
  return out;
}

describe('wording', () => {
  it('S1 variables and Data sources', () => {
    expect(render(variablesW)).toMatchSnapshot();
    expect(variablesW.TYPES).toMatchSnapshot();
    expect(variablesW.SHORT_FORMATS).toMatchSnapshot();
    expect(variablesW.FORMATS).toMatchSnapshot();
    expect(render(datasourcesW)).toMatchSnapshot();
    expect(datasourcesW.TYPE_HELP).toMatchSnapshot();
    expect(variablesW.FIELD_RANGE(0,999)).toBe('0 to 999, ');
    expect(variablesW.FIELD_RANGE(undefined,999)).toBe('up to 999, ');
    expect(variablesW.FIELD_RANGE(0,undefined)).toBe('0 or more, ');
    expect(variablesW.FIELD_RANGE()).toBe('');
  });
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
      ...Object.values(render(variablesW)),
      ...Object.values(render(datasourcesW)),
      ...Object.values(render(shell)),
      ...Object.values(render(errors)),
      ...Object.values(render(playout)),
      ...Object.values(render(takeid)),
    ]) {
      expect(text).not.toMatch(/\{"|\/Users\/|\b[45]\d\d\b/);
    }
  });
});

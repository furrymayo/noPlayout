// ADR 0131 (ADR-I): U2's on-screen strings (strip, data panel, recovery) listed for Usopp's
// wording card. The snapshot (`__snapshots__/wording-u2.test.ts.snap`) is the review artefact.
import { describe, expect, it } from 'vitest';
import { data } from './data.ts';
import { recovery } from './recovery.ts';
import { strip } from './strip.ts';

function render(table: Record<string, unknown>): Record<string, string> {
  const out: Record<string, string> = {};
  for (const [key, value] of Object.entries(table)) {
    if (typeof value === 'function') {
      const args = ['{a}', '{b}', '{c}'].slice(0, value.length);
      out[key] = String((value as (...a: string[]) => string)(...args));
    } else {
      out[key] = String(value);
    }
  }
  return out;
}

describe('wording (U2)', () => {
  it('strip', () => {
    expect(render(strip)).toMatchSnapshot();
  });
  it('data', () => {
    expect(render(data)).toMatchSnapshot();
  });
  it('recovery', () => {
    expect(render(recovery)).toMatchSnapshot();
  });
  it('no developer artefacts: no JSON, paths or status codes in any string', () => {
    for (const text of [...Object.values(render(strip)), ...Object.values(render(data)), ...Object.values(render(recovery))]) {
      expect(text).not.toMatch(/\{"|\/Users\/|\b[45]\d\d\b/);
    }
  });
});

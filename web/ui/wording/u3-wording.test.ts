// ADR 0131 (ADR-I) for U3's screens: every on-screen string of the wizard, Settings and
// Health, listed for Usopp's wording card (`__snapshots__/u3-wording.test.ts.snap`).
import { describe, expect, it } from 'vitest';
import { health } from './health.ts';
import { settings } from './settings.ts';
import { setup } from './setup.ts';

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

describe('wording (U3)', () => {
  it('setup', () => {
    expect(render(setup)).toMatchSnapshot();
  });
  it('settings', () => {
    expect(render(settings)).toMatchSnapshot();
  });
  it('health', () => {
    expect(render(health)).toMatchSnapshot();
  });
  it('no developer artefacts: no JSON, paths or status codes in any string', () => {
    // "the last 500 log lines" (r3 p.17) is a count, not a status code.
    const { DIAGNOSTICS_HELP: _count, ...rest } = render(settings);
    for (const text of [...Object.values(render(setup)), ...Object.values(rest), ...Object.values(render(health))]) {
      expect(text).not.toMatch(/\{"|\/Users\/|\b[45]\d\d\b/);
    }
  });
});

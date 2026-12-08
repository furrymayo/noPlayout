import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

describe('M5 feature boundary', () => {
  it('selects a driver entry only in the explicit acceptance mode', () => {
    const config = readFileSync(new URL('../../vite.config.ts', import.meta.url), 'utf8');
    expect(config).toContain("mode === 'm5-acceptance'");
    expect(config).toContain('/acceptance/entry.ts');
  });
  it('keeps the native bootstrap outside ordinary compiled app builds', () => {
    const main = readFileSync(new URL('../../../crates/noplayout-app/src/main.rs', import.meta.url), 'utf8');
    expect(main).toContain('#[cfg(feature = "m5-acceptance")]\nmod acceptance;');
    const build = readFileSync(new URL('../../../crates/noplayout-app/build.rs', import.meta.url), 'utf8');
    expect(build).toContain('CARGO_FEATURE_M5_ACCEPTANCE');
    expect(build).toContain('noplayout-m5-acceptance');
  });
});

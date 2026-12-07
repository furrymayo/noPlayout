// Times as on screen (m4-wording: "14:52:30" today, "5 Dec 22:14" otherwise; UI.md §0.2 clock).
import { describe, expect, it } from 'vitest';
import { clock, when } from './time.ts';

describe('clock', () => {
  it('24 h with seconds, or 12 h with AM/PM', () => {
    const d = new Date(2026, 11, 6, 14, 32, 7);
    expect(clock(d, true)).toBe('14:32:07');
    expect(clock(d, false)).toBe('2:32:07 PM');
    expect(clock(new Date(2026, 11, 6, 0, 5, 9), false)).toBe('12:05:09 AM');
    expect(clock(new Date(2026, 11, 6, 12, 0, 0), false)).toBe('12:00:00 PM');
  });
});

describe('when', () => {
  const now = new Date(2026, 11, 6, 15, 0, 0);
  it('today → time with seconds; another day → "5 Dec 22:14"', () => {
    expect(when(new Date(2026, 11, 6, 14, 52, 30).getTime(), now)).toBe('14:52:30');
    expect(when(new Date(2026, 11, 5, 22, 14, 3).getTime(), now)).toBe('5 Dec 22:14');
    expect(when(new Date(2026, 10, 26, 14, 2).toISOString(), now)).toBe('26 Nov 14:02');
    expect(when('garbage', now)).toBe('');
  });
});

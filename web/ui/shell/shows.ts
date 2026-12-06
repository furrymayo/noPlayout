// The "Open show ▸" order (m4-wording Q4): A→Z by name while `ShowSummary` has no modified
// time; newest first once GAP-E7's `modifiedUtcMs` lands (then the label gains the time).

import type { ShowSummary } from '../lib/types.ts';

export function sortShows(shows: readonly ShowSummary[]): ShowSummary[] {
  const dated = shows.length > 0 && shows.every((s) => typeof s.modifiedUtcMs === 'number');
  const out = [...shows];
  if (dated) {
    out.sort((a, b) => (b.modifiedUtcMs ?? 0) - (a.modifiedUtcMs ?? 0) || a.name.localeCompare(b.name));
  } else {
    out.sort((a, b) => a.name.localeCompare(b.name, undefined, { sensitivity: 'base' }));
  }
  return out;
}

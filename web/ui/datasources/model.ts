import type { VariableDraft, VariableView } from '../lib/types.ts';
import { datasourcesW as W } from '../wording/datasources.ts';
import { clockValueMs } from '../lib/variable-format.ts';
import { displayClock } from '../lib/variable-labels.ts';

export function resetTransitions(items: VariableView[], nowUs: number): string {
  const changed = items.flatMap(v => {
    if (v.type === 'clock') {
      const value = clockValueMs(v, nowUs), reset = v.resetValuesMs[0]!;
      return value === reset ? [] : [`${v.name} ${displayClock(v, value)} → ${displayClock(v, reset)}`];
    }
    const label = (value: number | string | boolean) => value === '' ? '(empty)' : typeof value === 'boolean' ? value ? 'Yes' : 'No' : String(value);
    return v.value === v.start ? [] : [`${v.name} ${label(v.value)} → ${label(v.start)}`];
  });
  return `${changed.slice(0, 4).join(', ')}${changed.length > 4 ? ` and ${changed.length - 4} more` : ''}${changed.length ? '.' : ''}`;
}
/** Reserve the suffix first, including its counter, then trim the base to 60 characters. */
export function copyName(name: string, names: string[]): string {
  const used = new Set(names.map(n => n.toLowerCase()));
  for (let n = 1; ; n++) {
    const suffix = W.COPY_SUFFIX('', n);
    const base = [...name].slice(0, 60 - [...suffix].length).join('').trimEnd();
    const candidate = W.COPY_SUFFIX(base, n);
    if (!used.has(candidate.toLowerCase())) return candidate;
  }
}
/** Preserve identity, settings and sampled current value for delete undo; no runtime-only keys. */
export function draftOf(v: VariableView, nowUs: number): VariableDraft {
  const common = { id: v.id, name: v.name, subLabel: v.subLabel, remoteName: v.remoteName, inPlayout: v.inPlayout };
  switch (v.type) {
    case 'number': return { ...common, type: v.type, start: v.start, min: v.min, max: v.max, steps: [...v.steps], value: v.value };
    case 'text': return { ...common, type: v.type, start: v.start, quickValues: [...v.quickValues], value: v.value };
    case 'yesNo': return { ...common, type: v.type, start: v.start, value: v.value };
    case 'clock': return { ...common, type: v.type, direction: v.direction, resetValuesMs: [...v.resetValuesMs], tenthsUnderMinute: v.tenthsUnderMinute, follows: v.follows, value: { ms: Math.trunc(clockValueMs(v, nowUs)) } };
  }
}
export function parseTime(text: string): number | null {
  const m = text.trim().match(/^(?:(\d+):([0-5]\d)|(\d+))(?:\.(\d))?$/);
  if (!m) return null;
  return (m[1] ? Number(m[1]) * 60 + Number(m[2]) : Number(m[3])) * 1000 + Number(m[4] ?? 0) * 100;
}

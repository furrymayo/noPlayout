import type { VariableDraft, VariableView } from '../lib/types.ts';
import { clockValueMs } from '../lib/variable-format.ts';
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

// ADR 0175: presentation mirror of noplayout-datasource::{clock,format}.
import type { ClockDirection, LinkFormat, VariableType, VariableView } from './types.ts';
export type FieldKind = 'text' | 'integer' | 'number' | 'boolean' | 'choice';
export interface FormatField { kind: FieldKind; min?: number | null; max?: number | null; choices?: { value: string; label: string }[] }
export function fieldKind(p: Record<string, unknown>): FieldKind | null {
  const type = Array.isArray(p.type) ? p.type.find(t => t !== 'null') : p.type;
  if (type === 'object' || type === 'array') return null;
  if (Array.isArray(p.enum) || Array.isArray(p.oneOf)) return 'choice';
  return type === 'string' ? 'text' : type === 'integer' || type === 'number' || type === 'boolean' ? type : null;
}
export function formatsFor(type: VariableType, kind: FieldKind): LinkFormat[] {
  if (type === 'clock') return kind === 'text' ? ['mss-tenths', 'mss', 'seconds', 'seconds-tenths'] : kind === 'integer' ? ['seconds'] : kind === 'number' ? ['seconds', 'tenths'] : [];
  if (type === 'number') return kind === 'text' ? ['as-is', 'ordinal', 'upper-case'] : kind === 'integer' || kind === 'number' ? ['identity'] : [];
  if (type === 'text') return kind === 'text' ? ['identity', 'upper-case'] : kind === 'choice' ? ['match-choice'] : [];
  return kind === 'boolean' ? ['identity'] : [];
}
export function incompatibleReason(type: VariableType, kind: FieldKind): string | null {
  if (formatsFor(type, kind).length) return null;
  const subject = type === 'text' ? 'Text' : type === 'yesNo' ? 'Yes/No' : `A ${type}`;
  const word = kind === 'integer' ? 'whole-number' : kind === 'boolean' ? 'Yes/No' : kind;
  return `${subject} can't feed a ${word} field.`;
}
function units(ms: number, direction: ClockDirection, unitMs: number): number {
  return (direction === 'down' ? Math.ceil : Math.floor)(ms / unitMs);
}
function decimal(tenths: number): string {
  const a = Math.abs(tenths);
  return `${tenths < 0 ? '-' : ''}${Math.floor(a / 10)}.${a % 10}`;
}
export function clockDisplay(valueMs: number, direction: ClockDirection, tenthsUnderMinute: boolean): string {
  if (tenthsUnderMinute && (direction === 'down' ? valueMs <= 59900 : valueMs < 60000)) return decimal(units(valueMs, direction, 100));
  const sec = units(valueMs, direction, 1000), a = Math.abs(sec);
  return `${sec < 0 ? '-' : ''}${Math.floor(a / 60)}:${String(a % 60).padStart(2, '0')}`;
}
export function clockValueMs(view: Extract<VariableView, { type: 'clock' }>, nowUs: number): number {
  const elapsed = view.running && view.anchorServerUs !== null ? Math.max(0, nowUs - view.anchorServerUs) / 1000 : 0;
  return view.direction === 'down' ? Math.max(0, view.valueMs - elapsed) : view.valueMs + elapsed;
}
/** No matching choice returns undefined: the caller keeps the field's last value. */
export function formatValue(view: VariableView, format: LinkFormat, nowUs: number, field?: FormatField): string | number | boolean | undefined {
  if (field && !formatsFor(view.type, field.kind).includes(format)) throw new Error("That format doesn't fit this field.");
  if (view.type === 'clock') {
    const ms = clockValueMs(view, nowUs);
    if (format === 'mss-tenths' || format === 'mss') return clockDisplay(ms, view.direction, format === 'mss-tenths');
    if (format === 'seconds-tenths') return decimal(units(ms, view.direction, 100));
    if (format === 'tenths') return units(ms, view.direction, 100) / 10;
    const sec = units(ms, view.direction, 1000);
    return field?.kind === 'text' ? String(sec) : sec;
  }
  if (view.type === 'number') {
    if (format === 'identity') return Math.min(field?.max ?? Infinity, Math.max(field?.min ?? -Infinity, view.value));
    if (format === 'ordinal') {
      const a = Math.abs(view.value), suffix = a % 100 >= 11 && a % 100 <= 13 ? 'th' : ({ 1: 'st', 2: 'nd', 3: 'rd' }[a % 10] ?? 'th');
      return `${view.value}${suffix}`;
    }
    return String(view.value);
  }
  if (view.type === 'yesNo') return view.value;
  if (format === 'upper-case') return view.value.toUpperCase();
  if (format === 'match-choice') return field?.choices?.find(c => c.value.toLowerCase() === view.value.toLowerCase() || c.label.toLowerCase() === view.value.toLowerCase())?.value;
  return view.value;
}

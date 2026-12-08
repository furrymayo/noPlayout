import { expect, it } from 'vitest';
import { clockDisplay, formatsFor, incompatibleReason, formatValue, fieldKind } from './variable-format.ts';
import vectors from './__fixtures__/format-vectors.json';
import type { ClockDirection, LinkFormat, VariableType, VariableView } from './types.ts';
import type { FieldKind, FormatField } from './variable-format.ts';

it('mirrors every Rust-generated format, clock boundary and incompatibility reason', () => {
  for (const v of vectors.values) {
    expect(formatValue(v.view as VariableView, v.format as LinkFormat, v.nowUs, v.field as FormatField) ?? null, JSON.stringify(v)).toEqual(v.expected);
  }
  for (const v of vectors.pairs) {
    expect(formatsFor(v.type as VariableType, v.kind as FieldKind)).toEqual(v.formats);
    expect(incompatibleReason(v.type as VariableType, v.kind as FieldKind)).toEqual(v.reason);
  }
  for (const v of vectors.clocks) expect(clockDisplay(v.valueMs, v.direction as ClockDirection, v.tenths)).toBe(v.expected);
});
it('maps scalar schemas, including choices, but not nested data', () => {
  expect(fieldKind({ type: 'string' })).toBe('text');
  expect(fieldKind({ type: 'integer' })).toBe('integer');
  expect(fieldKind({ type: 'number' })).toBe('number');
  expect(fieldKind({ type: 'boolean' })).toBe('boolean');
  expect(fieldKind({ oneOf: [{ const: 'a', title: 'A' }] })).toBe('choice');
  expect(fieldKind({ type: 'array' })).toBeNull();
  expect(fieldKind({ type: 'object' })).toBeNull();
});

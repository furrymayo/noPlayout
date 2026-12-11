import { expect, it } from 'vitest';
import { datasourcesW as D } from './datasources.ts';
import { variablesW as V } from './variables.ts';
import { copyName } from '../datasources/model.ts';
const fields = ['10 Scorebug · Home score', '13 Stat card · Home', '15 Board · Timeout · Home'];
it('delete confirmations have the exact zero, one and plural forms', () => {
  expect(D.DELETE_BODY(0, '44', '', 'Home score')).toBe('Nothing is linked to it. Companion buttons that change Home score will stop working.');
  expect(D.DELETE_BODY(1, '44', fields[0]!, 'Home score')).toBe('1 field is linked to it. It becomes a typed field and keeps 44: 10 Scorebug · Home score. Companion buttons that change Home score will stop working.');
  expect(D.DELETE_BODY(3, '44', fields.join(', '), 'Home score')).toBe('3 fields are linked to it. They become typed fields and keep 44: 10 Scorebug · Home score, 13 Stat card · Home, 15 Board · Timeout · Home. Companion buttons that change Home score will stop working.');
});
it('deleted toast keeps its headline, uses singular/plural and caps at three', () => {
  expect(D.DELETED_FIELDS('Home score', [])).toBe('Home score deleted.');
  expect(D.DELETED_FIELDS('Home score', fields.slice(0, 1))).toBe('Home score deleted. 10 Scorebug · Home score is now typed.');
  expect(D.DELETED_FIELDS('Home score', fields)).toBe('Home score deleted. 3 fields are now typed: 10 Scorebug · Home score, 13 Stat card · Home, 15 Board · Timeout · Home.');
  expect(D.DELETED_FIELDS('Home score', [...fields, 'four', 'five'])).toBe('Home score deleted. 5 fields are now typed: 10 Scorebug · Home score, 13 Stat card · Home, 15 Board · Timeout · Home, +2 more.');
});
it('ranges in the footer and settings omit absent bounds', () => {
  expect([V.FIELD_RANGE(0,999),V.FIELD_RANGE(0),V.FIELD_RANGE(undefined,999),V.FIELD_RANGE()]).toEqual(['0 to 999, ','0 or more, ','up to 999, ','']);
  expect([D.NUMBER_SETTINGS(0,999,'0'),D.NUMBER_SETTINGS(0,null,'0'),D.NUMBER_SETTINGS(null,999,'0'),D.NUMBER_SETTINGS(null,null,'0')]).toEqual(['0 to 999 · starts at 0','0 or more · starts at 0','up to 999 · starts at 0','starts at 0']);
  expect(V.FIELD_LABEL('', 'Scorebug', 'Home score')).toBe('Scorebug · Home score');
});
it('duplicates count case-insensitively and trim the base, not the suffix', () => {
  expect(copyName('Home score', [])).toBe('Home score copy');
  expect(copyName('Home score', ['HOME SCORE COPY', 'Home score copy 2'])).toBe('Home score copy 3');
  const base = 'é'.repeat(60), first = copyName(base, []), second = copyName(base, [first]);
  expect([...first]).toHaveLength(60); expect(first.endsWith(' copy')).toBe(true);
  expect([...second]).toHaveLength(60); expect(second.endsWith(' copy 2')).toBe(true);
});

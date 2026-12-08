// ADR 0140: each GDD type, the array editor, validation and the filled-keys-only payload.
import { describe, expect, it } from 'vitest';
import {
  type GddProperty,
  defaultsOf,
  fieldForPointer,
  fieldsOf,
  filledPayload,
  humanize,
  kindOf,
  labelOf,
  newRow,
  parseNumber,
  validate,
  validateAll,
} from './model.ts';

/** The Basketball scorebug's shape (reference/basketball-ograf-package), trimmed. */
const scorebug: GddProperty = {
  type: 'object',
  properties: {
    awayAbbr: { type: 'string', gddType: 'single-line', default: 'RIV', maxLength: 4 },
    awayScore: { type: 'integer', default: 0, minimum: 0 },
    gameClock: { type: 'string', gddType: 'single-line', default: '20:00', pattern: '^\\d{1,2}:\\d{2}$' },
    clockRunning: { type: 'boolean', default: false },
    possession: {
      type: 'string',
      gddType: 'select',
      enum: ['none', 'away', 'home'],
      gddOptions: { labels: { none: 'None', away: 'Away', home: 'Home' } },
      default: 'none',
    },
    awayColor: { type: 'string', gddType: 'color-rrggbb', default: '#1f4fa3' },
    awayLogo: { type: 'string', gddType: 'file-path/image-path', default: 'assets/away-logo.svg' },
    notes: { type: 'string', gddType: 'multi-line' },
    dwellSeconds: { type: 'number', default: 6, minimum: 1, maximum: 60 },
    items: {
      type: 'array',
      items: {
        type: 'object',
        properties: { team1: { type: 'string', gddType: 'single-line', default: '' }, score1: { type: 'string' } },
      },
      default: [{ team1: 'WESTFIELD', score1: '71' }],
    },
    tags: { type: 'array', items: { type: 'string' } },
    nested: { type: 'object', properties: { deep: { type: 'object', properties: { x: { type: 'string' } } } } },
    matrix: { type: 'array', items: { type: 'array', items: { type: 'string' } } },
    mystery: { type: 'null' as string },
    secret: { type: 'string', hidden: true },
    _darkText: { type: 'integer', gddType: 'select', enum: [0, 1], gddOptions: { labels: { '0': 'Light', '1': 'Dark' } } },
    last: { type: 'string', order: 1 },
    first: { type: 'string', order: 0 },
  },
  required: ['awayAbbr'],
};

describe('labels', () => {
  it.each([
    ['homeScore', 'Home score'],
    ['_Value 1', 'Value 1'],
    ['away_logo', 'Away logo'],
    ['eventSubtitle', 'Event subtitle'],
    ['X', 'X'],
  ])('humanize %s → %s', (key, label) => {
    expect(humanize(key)).toBe(label);
  });
  it('GDD label, then title, then the key', () => {
    expect(labelOf('x', { label: 'Team' })).toBe('Team');
    expect(labelOf('x', { title: 'Color' })).toBe('Color');
    expect(labelOf('homeScore', {})).toBe('Home score');
  });
});

describe('kinds (ADR 0140 subset)', () => {
  const fields = fieldsOf(scorebug);
  const kind = (key: string) => fields.find((f) => f.key === key)?.kind;
  it.each([
    ['awayAbbr', 'text'],
    ['awayScore', 'integer'],
    ['gameClock', 'text'],
    ['clockRunning', 'boolean'],
    ['possession', 'select'],
    ['awayColor', 'color'],
    ['awayLogo', 'path'],
    ['notes', 'multiline'],
    ['dwellSeconds', 'number'],
    ['items', 'array'],
    ['tags', 'array'],
    ['nested', 'object'],
    ['matrix', 'unsupported'],
    ['mystery', 'unsupported'],
    ['_darkText', 'select'],
  ])('%s → %s', (key, expected) => {
    expect(kind(key)).toBe(expected);
  });

  it('hidden fields are left out; `order` sorts first, declaration order breaks ties', () => {
    expect(fields.find((f) => f.key === 'secret')).toBeUndefined();
    expect(fields.map((f) => f.key).slice(0, 2)).toEqual(['first', 'last']);
    expect(fields.map((f) => f.key).indexOf('awayAbbr')).toBe(2);
  });

  it('select carries labelled options; integer enums keep their numbers', () => {
    const p = fields.find((f) => f.key === 'possession')!;
    expect(p.options).toEqual([
      { value: 'none', label: 'None' },
      { value: 'away', label: 'Away' },
      { value: 'home', label: 'Home' },
    ]);
    expect(fields.find((f) => f.key === '_darkText')!.options).toEqual([
      { value: 0, label: 'Light' },
      { value: 1, label: 'Dark' },
    ]);
  });

  it('an array of objects has a row model one level deep; a nested object inside is unsupported', () => {
    const items = fields.find((f) => f.key === 'items')!;
    expect(items.item?.kind).toBe('object');
    expect(items.item?.fields?.map((f) => f.key)).toEqual(['team1', 'score1']);
    expect(fields.find((f) => f.key === 'tags')!.item?.kind).toBe('text');
    const nested = fields.find((f) => f.key === 'nested')!;
    expect(nested.fields?.[0]?.kind).toBe('unsupported');
  });

  it('`["string","null"]` is an optional string', () => {
    expect(kindOf({ type: ['string', 'null'], gddType: 'single-line' })).toBe('text');
  });
});

describe('defaults', () => {
  it('collects the manifest defaults (one level, nested objects merged)', () => {
    const d = defaultsOf(scorebug);
    expect(d.awayAbbr).toBe('RIV');
    expect(d.items).toEqual([{ team1: 'WESTFIELD', score1: '71' }]);
    expect(d).not.toHaveProperty('notes');
    expect(defaultsOf({ type: 'object', properties: { o: { type: 'object', properties: { a: { type: 'string', default: 'x' } } } } })).toEqual({
      o: { a: 'x' },
    });
  });
  it('a new array row comes from the item defaults', () => {
    const items = fieldsOf(scorebug).find((f) => f.key === 'items')!;
    expect(newRow(items.item)).toEqual({ team1: '', score1: '' });
    expect(newRow(fieldsOf(scorebug).find((f) => f.key === 'tags')!.item)).toBe('');
  });
});

describe('numbers keep their raw text until they parse', () => {
  it.each([
    ['12', 'integer', { value: 12 }],
    ['-3', 'integer', { value: -3 }],
    ['1.5', 'integer', { error: 'Use a whole number' }],
    ['1.5', 'number', { value: 1.5 }],
    ['abc', 'number', { error: 'Use a number' }],
    ['abc', 'integer', { error: 'Use a whole number' }],
    ['', 'integer', { empty: true }],
    ['  7 ', 'integer', { value: 7 }],
  ] as const)('%s as %s', (raw, kind, expected) => {
    expect(parseNumber(raw, kind)).toEqual(expected);
  });
});

describe('validation (m4-wording texts)', () => {
  const fields = fieldsOf(scorebug);
  const f = (key: string) => fields.find((x) => x.key === key)!;
  it.each([
    ['awayAbbr', '', 'Enter a value'],
    ['awayAbbr', 'RIVER', 'Use at most 4 characters'],
    ['awayAbbr', 'RIV', null],
    ['awayScore', 1.5, 'Use a whole number'],
    ['awayScore', -1, 'Use 0 or more'],
    ['awayScore', 'x', 'Use a whole number'],
    ['awayScore', undefined, null],
    ['dwellSeconds', 0, 'Use a number from 1 to 60'],
    ['dwellSeconds', 61, 'Use a number from 1 to 60'],
    ['dwellSeconds', 6.5, null],
    ['gameClock', '7:43', null],
    ['gameClock', 'seven', "This doesn't match the format the graphic expects"],
    ['possession', 'left', 'Choose one of the options'],
    ['possession', 'home', null],
    ['awayColor', '#12', "This doesn't match the format the graphic expects"],
    ['awayColor', '#1f4fa3', null],
    ['clockRunning', true, null],
    ['items', [{ team1: 'A', score1: '1' }], null],
    ['notes', 'any\nthing', null],
  ])('%s = %j → %s', (key, value, expected) => {
    expect(validate(f(key), value)).toBe(expected);
  });

  it('max only / exclusive bounds', () => {
    expect(validate({ key: 'n', label: 'N', kind: 'number', required: false, max: 9 }, 10)).toBe('Use 9 or less');
    expect(validate({ key: 'n', label: 'N', kind: 'number', required: false, min: 0, exclusiveMin: true }, 0)).toBe('Use 0 or more');
  });

  it('validateAll maps errors by key and skips unsupported fields', () => {
    expect(validateAll(fields, { awayAbbr: '', awayScore: 2.5, matrix: 'junk' })).toEqual({
      awayAbbr: 'Enter a value',
      awayScore: 'Use a whole number',
    });
  });
});

describe('payload forms send only filled keys (UI.md §2.10 a)', () => {
  const setClock = fieldsOf({
    type: 'object',
    properties: {
      gameClock: { type: 'string', label: 'Game clock', gddType: 'single-line', default: '' },
      shotClock: { type: 'string', label: 'Shot clock', gddType: 'single-line', default: '' },
      seconds: { type: 'integer' },
      flag: { type: 'boolean' },
    },
  });
  it('empty strings and undefined are left out; false and 0 are values', () => {
    expect(filledPayload(setClock, { gameClock: '7:43', shotClock: '', seconds: undefined })).toEqual({ gameClock: '7:43' });
    expect(filledPayload(setClock, { seconds: 0, flag: false })).toEqual({ seconds: 0, flag: false });
    expect(filledPayload(setClock, {})).toEqual({});
  });
  it('422 pointers map to the field (also under /data for item patches)', () => {
    expect(fieldForPointer('/points')).toBe('points');
    expect(fieldForPointer('/rows/2/name')).toBe('rows');
    expect(fieldForPointer('/data/homeScore')).toBe('homeScore');
    expect(fieldForPointer('/a~1b~0c')).toBe('a/b~c');
    expect(fieldForPointer('/discount%')).toBe('discount%');
    expect(fieldForPointer('')).toBeNull();
  });
});

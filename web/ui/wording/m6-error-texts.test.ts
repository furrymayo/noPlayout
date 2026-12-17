// The committed audit is the expectation, never a snapshot regenerated from live wording.
// Missing rows stay explicit; this gate does not turn copy gaps into product fixes.
import { readFileSync, existsSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { expect, it } from 'vitest';

const repo = fileURLToPath(new URL('../../../', import.meta.url));
const markdown = readFileSync(`${repo}docs/m6/error-texts.md`, 'utf8');
interface Row {
  id: string; ref: string; spec: string; key: string; args: unknown[]; actual: string | null;
  renderer: string; status: 'tested' | 'untested' | 'mismatched' | 'missing'; note: string;
}
const corpus = markdown.match(/```json\n([\s\S]*?)\n```/);
if (!corpus) throw new Error('error-text audit corpus missing');
const rows = JSON.parse(corpus[1]!) as Row[];
import * as health from '../health.ts';
import * as setupWords from './setup.ts';
import * as shellWords from './shell.ts';
import * as dataWords from './data.ts';
import * as playoutWords from './playout.ts';
import * as takeidWords from './takeid.ts';
import * as recoveryWords from './recovery.ts';
import * as settingsWords from './settings.ts';
import * as variableWords from './variables.ts';
import * as datasourceWords from './datasources.ts';
import * as healthWords from './health.ts';
const modules: Record<string, Record<string, unknown>> = {
  'health.ts': health, 'wording/setup.ts': setupWords, 'wording/shell.ts': shellWords,
  'wording/data.ts': dataWords, 'wording/playout.ts': playoutWords, 'wording/takeid.ts': takeidWords,
  'wording/recovery.ts': recoveryWords, 'wording/settings.ts': settingsWords,
  'wording/variables.ts': variableWords, 'wording/datasources.ts': datasourceWords,
  'wording/health.ts': healthWords,
};

function evaluate(row: Row, registry = modules): unknown {
  const [source, selector] = row.key.split('#');
  if (!source || !selector) throw new Error(`${row.id}: invalid locator`);
  if (source.startsWith('rust:')) {
    // Protect actual production literals, not copies in their tests/comments. Templates are
    // sampled in source order; real HTTP tests separately assert the rendered Rust messages.
    const text = readFileSync(`${repo}${source.slice(5)}`, 'utf8').split(/#\[cfg\(test\)\]\s*mod\s+tests\b/)[0]!;
    expect(text, row.id).toContain(JSON.stringify(selector));
    let i = 0;
    return selector.replace(/\{[^}]*\}/g, () => String(row.args[i++]));
  }
  const [path, property] = selector.split('->');
  let value: unknown = registry[source];
  for (const key of path!.split('.')) {
    expect(value, `${row.id}: ${row.key} missing before ${key}`).toBeDefined();
    value = (value as Record<string, unknown>)[key];
  }
  expect(value, `${row.id}: wording key disappeared`).toBeDefined();
  if (typeof value === 'function') value = value(...row.args);
  if (property) value = (value as Record<string, unknown>)[property];
  return value;
}

function assertSample(row: Row, registry = modules) {
  expect(evaluate(row, registry)).toBe(row.actual);
}

it.each(['missing', 'drift'])('the checklist guard rejects a %s wording key without changing product copy', mode => {
  const row = rows.find(r => r.key === 'wording/setup.ts#setup.NO_OUTPUT')!;
  const altered = { ...modules, 'wording/setup.ts': { ...setupWords, setup: {
    ...setupWords.setup, NO_OUTPUT: mode === 'missing' ? undefined : () => 'unapproved drift',
  } } };
  expect(() => assertSample(row, altered)).toThrow();
});

it('audit IDs/table/counts stay complete and truthful, including explicit gaps', () => {
  expect(new Set(rows.map(r => r.id)).size).toBe(rows.length);
  const table = markdown.split('\n').filter(line => /^\| E\d+ \|/.test(line));
  expect(table).toHaveLength(rows.length);
  const counts = (status: Row['status']) => rows.filter(r => r.status === status).length;
  expect(markdown).toContain(`**${rows.length} / ${counts('tested')} / ${counts('untested')} / ${counts('mismatched')} / ${counts('missing')}**`);
  for (const [i, row] of rows.entries()) {
    expect(table[i]).toContain(`| ${row.id} |`);
    expect(table[i]).toContain(`| ${row.key} |`);
    expect(table[i]).toContain(`| ${row.status} |`);
    expect(table[i]).toContain(row.spec.replaceAll('|', '&#124;'));
    expect(table[i]).toContain(row.renderer);
    if (row.status === 'missing') { expect(row.key).toBe('-'); expect(row.actual).toBeNull(); }
    else {
      expect(row.key).not.toBe('-');
      if (row.status === 'mismatched') expect(row.actual).not.toBe(row.spec);
      else expect(row.actual).toBe(row.spec);
      for (const path of row.renderer.split('; ')) {
        if (path.startsWith('web/')) expect(existsSync(`${repo}${path}`), `${row.id}: nonexistent renderer ${path}`).toBe(true);
      }
    }
  }
});

for (const row of rows.filter(r => r.key !== '-')) {
  it(`${row.id} ${row.ref}: ${row.key} [${row.status}]`, () => {
    assertSample(row);
  });
}

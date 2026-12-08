// The eight video formats (UI.md §1.1), one table mirroring `channelspec::FORMATS` (ADR 0108
// §3) in the engine's order, grouped by frame-rate family for the dropdown (r3 p.3). The only
// place a format label is spelled in the UI.

import type { VideoFormat } from '../lib/types.ts';
import { setup as W } from '../wording/setup.ts';

export type Family = '5994' | '50';

export interface FormatRow {
  label: string;
  format: VideoFormat;
  family: Family;
  /** 2160p rows carry "needs a strong GPU" (UI.md §1.1). */
  gpu: boolean;
  isDefault: boolean;
}

const f = (width: number, height: number, rateNum: number, rateDen: number): VideoFormat => ({
  width,
  height,
  rateNum,
  rateDen,
});

/** `channelspec::FORMATS`, same order; the first is the default (`Settings::default()`). */
export const FORMATS: readonly FormatRow[] = [
  { label: '1080p59.94', format: f(1920, 1080, 60000, 1001), family: '5994', gpu: false, isDefault: true },
  { label: '1080p50', format: f(1920, 1080, 50, 1), family: '50', gpu: false, isDefault: false },
  { label: '1080p29.97', format: f(1920, 1080, 30000, 1001), family: '5994', gpu: false, isDefault: false },
  { label: '1080p25', format: f(1920, 1080, 25, 1), family: '50', gpu: false, isDefault: false },
  { label: '720p59.94', format: f(1280, 720, 60000, 1001), family: '5994', gpu: false, isDefault: false },
  { label: '720p50', format: f(1280, 720, 50, 1), family: '50', gpu: false, isDefault: false },
  { label: '2160p29.97', format: f(3840, 2160, 30000, 1001), family: '5994', gpu: true, isDefault: false },
  { label: '2160p25', format: f(3840, 2160, 25, 1), family: '50', gpu: true, isDefault: false },
];

export const DEFAULT_FORMAT: VideoFormat = FORMATS[0]!.format;

export function sameFormat(a: VideoFormat, b: VideoFormat): boolean {
  return a.width === b.width && a.height === b.height && a.rateNum === b.rateNum && a.rateDen === b.rateDen;
}

export function formatRow(format: VideoFormat): FormatRow | null {
  return FORMATS.find((r) => sameFormat(r.format, format)) ?? null;
}

/** "1080p59.94"; an unknown format falls back to "{height}p{rate}". */
export function formatLabel(format: VideoFormat): string {
  const row = formatRow(format);
  if (row) return row.label;
  const rate = format.rateDen ? format.rateNum / format.rateDen : format.rateNum;
  const rateText = Number.isInteger(rate) ? String(rate) : rate.toFixed(2);
  return `${format.height}p${rateText}`;
}

/** `<select>` value ↔ format: the label is the key. */
export function formatByLabel(label: string): VideoFormat | null {
  return FORMATS.find((r) => r.label === label)?.format ?? null;
}

export interface FamilyGroup {
  family: Family;
  label: string;
  rows: FormatRow[];
}

/** The dropdown's groups (r3 p.3): the 59.94 / 29.97 family first, then 50 / 25. */
export function familyGroups(): FamilyGroup[] {
  const groups: FamilyGroup[] = [
    { family: '5994', label: W.FORMAT_FAMILY_5994, rows: [] },
    { family: '50', label: W.FORMAT_FAMILY_50, rows: [] },
  ];
  for (const row of FORMATS) {
    groups.find((g) => g.family === row.family)?.rows.push(row);
  }
  return groups;
}

/** The option text: "1080p59.94 · default", "2160p25 · needs a strong GPU". */
export function optionText(row: FormatRow): string {
  const tags: string[] = [];
  if (row.isDefault) tags.push(W.FORMAT_DEFAULT_TAG);
  if (row.gpu) tags.push(W.FORMAT_GPU_TAG);
  return tags.length ? `${row.label} · ${tags.join(' · ')}` : row.label;
}

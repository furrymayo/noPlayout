// Which banners the settings status produces (UI.md §2.6 item 2, §4.1 rows 7 and 8), as data
// so the derivation is unit-tested. Words from `wording/shell.ts`; the engine's own sentences
// (rejected reasons, degraded step/error) are shown verbatim, never paths (§0.4: the file name
// goes to Details).

import type { SettingsStatus } from '../../lib/types.ts';
import { when } from '../../lib/time.ts';
import { shell as W } from '../../wording/shell.ts';

export type BannerKind = 'degraded' | 'newer' | 'rejected';

export interface Banner {
  kind: BannerKind;
  tone: 'warn' | 'error';
  title?: string;
  text: string;
  /** Lines for the Details dialog. */
  details: string[];
}

export interface BannerOptions {
  dismissedRejected: boolean;
  now?: Date;
}

/** Order on screen: degraded (red, stays until fixed), newer, rejected. */
export function bannersFor(status: SettingsStatus | null, opts: BannerOptions): Banner[] {
  if (!status) return [];
  const out: Banner[] = [];
  const lastGood = status.lastGoodAt ? when(status.lastGoodAt, opts.now) : null;
  if (status.degraded.length > 0) {
    const sentences = status.degraded.map((d) => d.error).filter(Boolean);
    out.push({
      kind: 'degraded',
      tone: 'error',
      title: W.BANNER_DEGRADED_TITLE,
      text: [...sentences, W.BANNER_DEGRADED_SAVED].join(' '),
      details: status.degraded.flatMap((d) => [d.step, d.error, d.undoError].filter(Boolean)),
    });
  }
  if (status.newerVersionHeld) {
    out.push({
      kind: 'newer',
      tone: 'warn',
      text: lastGood ? W.BANNER_NEWER(lastGood) : W.BANNER_NEWER_NO_TIME,
      details: [],
    });
  }
  if (status.rejected.length > 0 && !opts.dismissedRejected) {
    const reasons = status.rejected.map((r) => r.reason).join('; ');
    out.push({
      kind: 'rejected',
      tone: 'warn',
      text: status.loadedFrom === 'defaults' ? W.BANNER_REJECTED_DEFAULTS(reasons)
        : lastGood ? W.BANNER_REJECTED(lastGood, reasons) : W.BANNER_REJECTED_NO_TIME(reasons),
      details: status.rejected.map((r) => `${r.file}: ${r.reason}`),
    });
  }
  return out;
}

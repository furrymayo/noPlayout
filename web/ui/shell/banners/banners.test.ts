// UI.md §2.6 item 2, §4.1 rows 7–8: which banners a settings status produces and their words.
import { describe, expect, it } from 'vitest';
import type { SettingsStatus } from '../../lib/types.ts';
import { bannersFor } from './banners.ts';

const clean: SettingsStatus = {
  harnessMode: false,
  loadedFrom: 'settings',
  rejected: [],
  migrated: null,
  newerVersionHeld: false,
  degraded: [],
  warnings: [],
};
const now = new Date('2026-12-06T15:00:00');

describe('bannersFor', () => {
  it('nothing for a clean status or no status', () => {
    expect(bannersFor(null, { dismissedRejected: false })).toEqual([]);
    expect(bannersFor(clean, { dismissedRejected: false })).toEqual([]);
  });

  it('rejected: the §2.6 text with the last-good time and the reasons; dismissable', () => {
    const status: SettingsStatus = {
      ...clean,
      loadedFrom: 'lastGood',
      lastGoodAt: '2026-11-26T14:02:00',
      rejected: [{ file: 'settings.json', reason: 'Video Board → NDI source name was empty', at: '2026-12-06T14:00:00' }],
    };
    const [b] = bannersFor(status, { dismissedRejected: false, now });
    expect(b?.kind).toBe('rejected');
    expect(b?.tone).toBe('warn');
    expect(b?.text).toBe(
      "Some settings couldn't be used, so noPlayout loaded your last good settings (saved 26 Nov 14:02). Rejected: Video Board → NDI source name was empty.",
    );
    expect(b?.details).toEqual(['settings.json: Video Board → NDI source name was empty']);
    expect(bannersFor(status, { dismissedRejected: true, now })).toEqual([]);
    const noTime = bannersFor({ ...status, lastGoodAt: undefined }, { dismissedRejected: false, now })[0];
    expect(noTime?.text).not.toContain('saved');
  });

  it('newer version: the §4.1 row 7 text', () => {
    const [b] = bannersFor({ ...clean, newerVersionHeld: true, lastGoodAt: '2026-11-26T14:02:00' }, { dismissedRejected: false, now });
    expect(b?.kind).toBe('newer');
    expect(b?.text).toBe(
      "These settings were written by a newer noPlayout. This version won't change them; it's running your last good settings (26 Nov 14:02). Changes you make aren't saved until you choose to replace them.",
    );
  });

  it('degraded: red, first, title + the engine sentences + "Your saved settings didn\'t change."', () => {
    const status: SettingsStatus = {
      ...clean,
      newerVersionHeld: true,
      degraded: [
        {
          channelId: '2',
          step: 'channel 2 ndi',
          error:
            "Changing Video Board's NDI mode failed, and noPlayout couldn't put the old setting back: the source name NOPLAYOUT Video Board is in use on the network. Main is running normally. Video Board is running with no NDI output.",
          undoError: 'in use',
        },
      ],
    };
    const banners = bannersFor(status, { dismissedRejected: false, now });
    expect(banners.map((b) => b.kind)).toEqual(['degraded', 'newer']);
    expect(banners[0]?.tone).toBe('error');
    expect(banners[0]?.title).toBe('Settings not fully applied.');
    expect(banners[0]?.text).toBe(
      "Changing Video Board's NDI mode failed, and noPlayout couldn't put the old setting back: the source name NOPLAYOUT Video Board is in use on the network. Main is running normally. Video Board is running with no NDI output. Your saved settings didn't change.",
    );
    expect(banners[0]?.details).toEqual(['channel 2 ndi', status.degraded[0]?.error, 'in use']);
  });
});

// Test fixtures for the U3 screens: the engine's default settings document
// (`Settings::default()`), a two-channel document, a channel health block and a playout
// snapshot. Test-only; never imported by a component.

import type { SenderHealth } from '../health.ts';
import type { ChannelHealthView, OnAirEntry, PlayoutSnapshot, Settings, SettingsStatus } from '../lib/types.ts';

export function defaultSettings(): Settings {
  return {
    schemaVersion: 1,
    server: { port: 8686, scope: 'anyone', accessToken: null },
    channels: [
      {
        id: '1',
        name: 'Main',
        format: { width: 1920, height: 1080, rateNum: 60000, rateDen: 1001 },
        layers: 10,
        web: { enabled: false },
        ndi: { enabled: true, sourceName: null, mode: 'fillAlpha', fillType: null },
      },
    ],
    hotkeys: {
      layout: 'standard',
      bindings: {
        take: ['Space'],
        takeAndAdvance: ['Shift+Space'],
        nextStep: ['ArrowRight'],
        out: ['Escape'],
        clearAll: ['Shift+Escape'],
        selectPrevious: ['ArrowUp'],
        selectNext: ['ArrowDown'],
        sendPending: ['Ctrl+Enter'],
      },
      inEditMode: false,
    },
    ui: {
      previewMonitors: null,
      clock24h: true,
      uiScale: 1,
      openLastShow: true,
      afterTakeSelectNext: false,
      newItemsLiveUpdates: true,
      newItemTakeId: 'nextFreeAfterAbove',
    },
    diagnostics: { logLevel: 'info' },
    rosstalk: { enabled: false, port: 7788 },
    sourceConnections: {},
  };
}

/** Main + Video Board (Separate Fill & Key). */
export function twoChannels(): Settings {
  const doc = defaultSettings();
  doc.channels.push({
    id: '2',
    name: 'Video Board',
    format: { ...doc.channels[0]!.format },
    layers: 10,
    web: { enabled: false },
    ndi: { enabled: true, sourceName: null, mode: 'separate', fillType: null },
  });
  return doc;
}

export function cleanStatus(over: Partial<SettingsStatus> = {}): SettingsStatus {
  return {
    harnessMode: false,
    loadedFrom: 'settings',
    rejected: [],
    migrated: null,
    newerVersionHeld: false,
    degraded: [],
    warnings: [],
    ...over,
  };
}

export function sender(over: Partial<SenderHealth> = {}): SenderHealth {
  return { name: 'NOPLAYOUT Main', kind: 'fill_alpha', state: 'sending', receivers: 2, detail: null, ...over };
}

export function channelHealth(over: Partial<ChannelHealthView> = {}): ChannelHealthView {
  return {
    id: '1',
    name: 'Main',
    format: { width: 1920, height: 1080, rate_num: 60000, rate_den: 1001, label: '1080p59.94' },
    frames: { rate_fps: 59.94, nominal_fps: 59.94, dropped: 0, duplicated: 0, last_drop_utc_ms: null, submit_blocked: 0, pair_partial: 0 },
    ndi: { enabled: true, layout: 'fill_alpha', fill_type: 'unshaped', senders: [sender()] },
    test_pattern: false,
    ...over,
  };
}

export function onAirEntry(over: Partial<OnAirEntry> = {}): OnAirEntry {
  return {
    takeSeq: 1,
    layer: 1,
    instanceId: 'i-scorebug',
    generation: 1,
    label: '10 Scorebug',
    graphicName: 'Scorebug',
    itemId: 'item-10',
    takeId: 10,
    phase: 'loaded',
    step: 1,
    stepCount: 1,
    atEnd: false,
    journalLen: 1284,
    ...over,
  };
}

export function snapshot(over: Partial<PlayoutSnapshot> = {}): PlayoutSnapshot {
  return {
    rev: 1,
    serverNow: { utcUs: 0, mono: { run: 'fixture', us: 0 } }, variables: [],
    show: { id: 'show-1', name: 'Home vs Away', revision: 1 },
    selected: null,
    tally: [],
    channels: { '1': { renderer: 'active', onAir: [] } },
    pending: {},
    autosave: { state: 'saved' },
    ...over,
  };
}

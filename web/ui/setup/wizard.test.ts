// ADR 0134: the wizard's model as a table: the formats table, channel add/remove/rename,
// source names following renames, mode/fill-type defaults, per-step validation (names unique,
// source names unique, "Turn on at least one output for Main"), first launch, Test rows.
import { describe, expect, it } from 'vitest';
import { channelHealth, cleanStatus, defaultSettings, sender, snapshot, twoChannels } from '../settings/fixtures.ts';
import { effectiveFillType, effectiveSourceName, separateNames } from '../settings/validate.ts';
import { DEFAULT_FORMAT, FORMATS, familyGroups, formatByLabel, formatLabel, optionText, sameFormat } from './formats.ts';
import {
  addChannel,
  canGoNext,
  canRemoveChannel,
  isFirstLaunch,
  joinNames,
  onAirChannelNames,
  removeChannel,
  renameChannel,
  setFillType,
  setNdiEnabled,
  setNdiMode,
  setShowFormat,
  setSourceName,
  skipToast,
  stepErrors,
  stepResult,
  testRows,
} from './wizard.ts';

describe('formats', () => {
  it('mirrors channelspec::FORMATS in order with 1080p59.94 as the default', () => {
    expect(FORMATS.map((f) => f.label)).toEqual([
      '1080p59.94',
      '1080p50',
      '1080p29.97',
      '1080p25',
      '720p59.94',
      '720p50',
      '2160p29.97',
      '2160p25',
    ]);
    expect(FORMATS[0]!.isDefault).toBe(true);
    expect(formatLabel(DEFAULT_FORMAT)).toBe('1080p59.94');
    expect(formatByLabel('720p50')).toEqual({ width: 1280, height: 720, rateNum: 50, rateDen: 1 });
    expect(formatByLabel('1080i50')).toBeNull();
  });
  it('groups by frame-rate family and tags 2160p rows', () => {
    const groups = familyGroups();
    expect(groups.map((g) => g.rows.map((r) => r.label))).toEqual([
      ['1080p59.94', '1080p29.97', '720p59.94', '2160p29.97'],
      ['1080p50', '1080p25', '720p50', '2160p25'],
    ]);
    expect(optionText(FORMATS[0]!)).toBe('1080p59.94 · default');
    expect(optionText(FORMATS[7]!)).toBe('2160p25 · needs a strong GPU');
    expect(optionText(FORMATS[1]!)).toBe('1080p50');
  });
  it('labels an unknown format from its numbers', () => {
    expect(formatLabel({ width: 1920, height: 1080, rateNum: 30, rateDen: 1 })).toBe('1080p30');
    expect(sameFormat(DEFAULT_FORMAT, { ...DEFAULT_FORMAT })).toBe(true);
  });
});

describe('channels', () => {
  it('adds up to four channels named "Channel n" with the show format, NDI on', () => {
    let doc = defaultSettings();
    doc = addChannel(doc);
    expect(doc.channels[1]).toMatchObject({ id: '2', name: 'Channel 2', layers: 10, ndi: { enabled: true, mode: 'fillAlpha', sourceName: null } });
    doc = addChannel(addChannel(doc));
    expect(doc.channels.map((c) => c.id)).toEqual(['1', '2', '3', '4']);
    expect(addChannel(doc)).toBe(doc);
  });
  it('removes any channel but 1 and reuses the freed id', () => {
    let doc = addChannel(addChannel(defaultSettings()));
    expect(canRemoveChannel(doc, '1')).toBe(false);
    expect(removeChannel(doc, '1')).toBe(doc);
    doc = removeChannel(doc, '2');
    expect(doc.channels.map((c) => c.id)).toEqual(['1', '3']);
    expect(addChannel(doc).channels.map((c) => c.id)).toEqual(['1', '3', '2']);
  });
  it('step 1 sets every channel’s format', () => {
    const doc = setShowFormat(twoChannels(), formatByLabel('720p50')!);
    expect(doc.channels.every((c) => formatLabel(c.format) === '720p50')).toBe(true);
    expect(stepResult(doc, 'format')).toBe('720p50');
    expect(stepResult(doc, 'channels')).toBe('2');
    expect(stepResult(doc, 'outputs')).toBeNull();
  });
  it.each([
    [['Main', 'Main'], '/channels/1/name', 'Another channel is already called "Main".'],
    [['Main', ' main '], '/channels/1/name', 'Another channel is already called "Main".'],
    [['Main', ''], '/channels/1/name', 'Enter a name.'],
    [['Main', 'Video Board'], null, null],
  ])('channel names %j → %s', (names, path, message) => {
    let doc = addChannel(defaultSettings());
    doc = renameChannel(doc, '2', names[1]!);
    const errors = stepErrors(doc, 'channels');
    if (path) {
      expect(errors).toEqual([{ path, message }]);
      expect(canGoNext(doc, 'channels')).toBe(false);
    } else {
      expect(errors).toEqual([]);
      expect(canGoNext(doc, 'channels')).toBe(true);
    }
  });
});

describe('outputs', () => {
  it('the source name follows the channel name until edited (D-001)', () => {
    let doc = addChannel(defaultSettings());
    expect(effectiveSourceName(doc.channels[1]!)).toBe('NOPLAYOUT Channel 2');
    doc = renameChannel(doc, '2', 'Video Board');
    expect(effectiveSourceName(doc.channels[1]!)).toBe('NOPLAYOUT Video Board');
    doc = setSourceName(doc, '2', 'BOARD');
    doc = renameChannel(doc, '2', 'Jumbotron');
    expect(effectiveSourceName(doc.channels[1]!)).toBe('BOARD');
    doc = setSourceName(doc, '2', '   ');
    expect(doc.channels[1]!.ndi.sourceName).toBeNull();
    expect(effectiveSourceName(doc.channels[1]!)).toBe('NOPLAYOUT Jumbotron');
  });
  it('separate mode names the two sources and switches the fill-type default (D-010/D-045)', () => {
    let doc = setNdiMode(defaultSettings(), '1', 'separate');
    expect(separateNames(doc.channels[0]!)).toEqual(['NOPLAYOUT Main FILL', 'NOPLAYOUT Main KEY']);
    expect(effectiveFillType(doc.channels[0]!.ndi)).toBe('shaped');
    doc = setNdiMode(doc, '1', 'fillAlpha');
    expect(effectiveFillType(doc.channels[0]!.ndi)).toBe('unshaped');
    doc = setFillType(doc, '1', 'shaped');
    expect(effectiveFillType(doc.channels[0]!.ndi)).toBe('shaped');
    expect(doc.channels[0]!.ndi.fillType).toBe('shaped');
  });
  it.each([
    ['same fill+alpha name', (d: ReturnType<typeof twoChannels>) => setSourceName(setNdiMode(d, '2', 'fillAlpha'), '2', 'NOPLAYOUT Main'), '/channels/1/ndi/sourceName', 'Another channel already uses this name.'],
    ['separate FILL clashes with a plain name', (d: ReturnType<typeof twoChannels>) => setSourceName(d, '1', 'NOPLAYOUT Video Board FILL'), '/channels/1/ndi/sourceName', 'Another channel already uses this name.'],
    ['NDI off on Main', (d: ReturnType<typeof twoChannels>) => setNdiEnabled(d, '1', false), '/channels/0/ndi/enabled', 'Turn on at least one output for Main'],
    ['NDI off on both', (d: ReturnType<typeof twoChannels>) => setNdiEnabled(setNdiEnabled(d, '1', false), '2', false), '/channels/1/ndi/enabled', 'Turn on at least one output for Video Board'],
  ])('outputs step refuses: %s', (_name, change, path, message) => {
    const errors = stepErrors(change(twoChannels()), 'outputs');
    expect(errors).toContainEqual({ path, message });
    expect(canGoNext(change(twoChannels()), 'outputs')).toBe(false);
  });
  it('a turned-off channel does not clash by name; the default two channels pass', () => {
    const doc = setSourceName(setNdiEnabled(twoChannels(), '2', false), '2', 'NOPLAYOUT Main');
    expect(stepErrors(doc, 'outputs').map((e) => e.path)).toEqual(['/channels/1/ndi/enabled']);
    expect(stepErrors(twoChannels(), 'outputs')).toEqual([]);
    expect(stepErrors(twoChannels(), 'format')).toEqual([]);
    expect(stepErrors(twoChannels(), 'test')).toEqual([]);
  });
});

describe('first launch and finish', () => {
  it('is the defaults outside the harness', () => {
    expect(isFirstLaunch(cleanStatus({ loadedFrom: 'defaults' }))).toBe(true);
    expect(isFirstLaunch(cleanStatus({ loadedFrom: 'defaults', harnessMode: true }))).toBe(false);
    expect(isFirstLaunch(cleanStatus({ loadedFrom: 'settings' }))).toBe(false);
    expect(isFirstLaunch(null)).toBe(false);
  });
  it('the Skip for now toast names Main’s source, with or without the runtime', () => {
    expect(skipToast(defaultSettings(), false)).toBe('Main sends as the NDI® source NOPLAYOUT Main. Change it any time in ⚙ → Output setup…');
    expect(skipToast(defaultSettings(), true)).toBe('Main sends as NOPLAYOUT Main once the NDI® Runtime is installed. Change it any time in ⚙ → Output setup…');
  });
  it('names the on-air channels for the re-run note', () => {
    const s = snapshot({ channels: { '1': { renderer: 'active', onAir: [] }, '2': { renderer: 'active', onAir: [{ takeSeq: 1, layer: 1, instanceId: 'x', generation: 1, label: '15 Board', graphicName: 'Board', phase: 'loaded', step: 1, stepCount: 1, atEnd: false, journalLen: 2 }] } } });
    expect(onAirChannelNames(s, (id) => (id === '2' ? 'Video Board' : 'Main'))).toEqual(['Video Board']);
    expect(joinNames(['Main', 'Video Board'])).toBe('Main and Video Board');
    expect(joinNames(['A', 'B', 'C'])).toBe('A, B and C');
    expect(joinNames([])).toBe('');
  });
});

describe('test step rows', () => {
  it.each([
    ['sending', sender(), 'ok', 'Sending', null],
    ['waiting', sender({ state: 'waiting', receivers: 0 }), 'warn', 'Waiting for a receiver', 'Open the source on your switcher or in NDI Studio Monitor (ndi.video/tools ↗).'],
    ['runtime missing', sender({ state: 'error', detail: 'NDI Runtime not installed' }), 'error', 'Not sending: NDI Runtime not installed', null],
    ['name in use', sender({ state: 'error', detail: 'the name is in use on the network' }), 'error', 'Not sending: the name is in use on the network', 'Another computer uses this name. Go Back and change the source name.'],
    ['starting', sender({ state: 'off' }), 'off', 'Starting…', null],
  ])('%s', (_name, s, tone, status, whatToDo) => {
    const rows = testRows(channelHealth({ ndi: { enabled: true, layout: 'fill_alpha', fill_type: null, senders: [s] } }));
    expect(rows).toHaveLength(1);
    expect(rows[0]).toMatchObject({ tone, status, whatToDo, label: 'NDI  NOPLAYOUT Main' });
  });
  it('no channel health → no rows', () => {
    expect(testRows(null)).toEqual([]);
  });
});

import { expect, it } from 'vitest';
import fixture from '../../fixtures/designed/contracts/editor-session/messages.json';
import { parseEditorMessage, type EditorDown, type EditorUp } from './editor-protocol';
import { EditorPage } from './editor-session';

/**
 * The editor session wire contract shared with E's Rust mirror (crates/noplayout-core/src/editor/
 * session.rs, ADR 0156 §11). The Rust test round-trips the same file; drift on either side fails.
 */
it('every engine→page frame in the shared fixture parses as the page would receive it', () => {
  const downs = fixture.down as unknown[];
  expect(downs).toHaveLength(10);
  for (const frame of downs) {
    const parsed: EditorDown = parseEditorMessage(JSON.stringify(frame));
    expect(parsed).toEqual(frame);
  }
  const kinds = downs.flatMap((d) => (d as { command?: { kind: string } }).command?.kind ?? []);
  expect(kinds).toEqual(['seek', 'play', 'pause', 'loop', 'setData', 'setPresentation', 'resume']);
});

it('the page answers every fixture command with the recorded result when no instance is loaded', async () => {
  const sent: EditorUp[] = [];
  const page = new EditorPage({
    send: (m) => { sent.push(m); },
    now: () => 0,
    create: () => Promise.reject(new Error('no loader in this test')),
    afterPaint: (cb) => cb(),
    role: 'editor',
  });
  for (const frame of fixture.down) {
    if (frame.type !== 'EditorCommand') continue;
    await page.receive(parseEditorMessage(JSON.stringify(frame)));
  }
  expect(sent).toEqual(fixture.results);
  page.close();
});

it('every page→engine frame in the shared fixture is a well-typed EditorUp', () => {
  // Compile-time: the literal shapes below are what the page sends; runtime: they equal the fixture.
  const ups: EditorUp[] = [
    { type: 'Register', channel: 'lease-1', role: 'editor', hostVersion: '0.0.1', inc: 7, token: 't0k3n' },
    { type: 'EditorCommandResult', requestId: 'r-seek', instanceId: 'i-1', generation: 1, statusCode: 200, painted: true, observation: { segmentId: 'in', timeMs: 250, paused: true, loop: false } },
    { type: 'EditorCommandResult', requestId: 'r-pres', instanceId: 'i-1', generation: 1, statusCode: 409, statusMessage: 'Stale presentation for this lease', painted: false },
    { type: 'EditorObservation', instanceId: 'i-1', generation: 1, segmentId: 'loop', timeMs: 1200.5, paused: false, loop: true },
    { type: 'EditorObservation', instanceId: 'i-1', generation: 1, timeMs: 0, paused: true, loop: false },
    { type: 'Result', seq: 1, instanceId: 'i-1', generation: 1, statusCode: 200 },
    { type: 'PageError', text: 'Editor page error' },
    { type: 'Beat', n: 3, rafCount: 30, lagMs: 1.5, lastAppliedSeq: 1 },
    { type: 'EditorCommandResult', requestId: 'r-resume', instanceId: 'i-1', generation: 1, statusCode: 200, painted: true, observation: { segmentId: 'in', timeMs: 250, paused: false, loop: false } },
  ];
  expect(ups).toEqual(fixture.up);
});

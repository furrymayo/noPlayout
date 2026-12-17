import { browserLoader } from './loader';
import { HostConnection, type LaunchIdentity } from './connection';
import { EditorPage } from './editor-session';
import { parseEditorMessage, type EditorDown, type EditorUp } from './editor-protocol';

export { EditorPage } from './editor-session';
export { parseEditorMessage } from './editor-protocol';
export type { EditorCommand, EditorDown, EditorUp } from './editor-protocol';

declare global {
  interface Window {
    noplayoutLaunch: (identity: LaunchIdentity) => void;
    v_noplayout: { serverNow: EditorPage['host']['serverNow'] };
  }
}
/**
 * The private editor page (ADR 0145 §11): launched by E's editor supervisor in the isolated editor
 * renderer, never on a program channel. `?session=<leaseId>` names the session; the engine
 * credentials the page through noplayoutLaunch exactly like a program page. Role is presentation
 * only. TODO(M5-E): the engine registers the private session route below and the editor-role
 * renderer that loads this page; see STATUS.md.
 */
const session = new URLSearchParams(location.search).get('session');
if (!session) throw new Error('Editor page requires a session');
document.documentElement.dataset.role = 'editor';
const stage = document.getElementById('layers')!;
let page: EditorPage | undefined;
const loader = browserLoader(stage, 'program', (graphic, identity) => page?.prepare(graphic, identity));
const connection = new HostConnection<EditorDown, EditorUp>({ channel: session, role: 'editor', origin: location.origin,
  path: `/ws/editor/${encodeURIComponent(session)}`, parse: parseEditorMessage,
  onOpen() {
    page?.close();
    page = new EditorPage({ send: (m) => connection.send(m), create: (p, identity) => loader.create(p, identity), now: () => performance.now(), role: 'editor' });
    page.host.startBeats();
  },
  onMessage(message, roundTripMs) { void page?.receive(message, roundTripMs).catch(() => connection.send({ type: 'PageError', text: 'Editor action dispatch failed' })); },
  onDisconnect() { page?.close(); page = undefined; },
});
window.noplayoutLaunch = (identity) => connection.launch(identity);
window.v_noplayout = { serverNow: () => {
  if (!page) throw new Error('Editor host is disconnected');
  return page.host.serverNow();
} };
let raf = 0;
function frame() { page?.host.animationFrame(); raf = requestAnimationFrame(frame); }
raf = requestAnimationFrame(frame);
window.addEventListener('error', () => connection.send({ type: 'PageError', text: 'Editor page error' }));
window.addEventListener('unhandledrejection', () => connection.send({ type: 'PageError', text: 'Unhandled editor promise rejection' }));
window.addEventListener('pagehide', () => { cancelAnimationFrame(raf); page?.close(); connection.close(); }, { once: true });

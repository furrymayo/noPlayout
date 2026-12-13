import { HostRuntime, type RuntimeAdapters } from './runtime';
import { GraphicLoader, browserAdapters } from './loader';
import { HostConnection, pageIdentity, type LaunchIdentity } from './connection';
import { startDiag, type Diag } from './diag';

export { HostRuntime } from './runtime';
export { GraphicLoader } from './loader';
export { HostConnection } from './connection';
export { ServerClock } from './clock';
export type * from './protocol';

declare global {
  interface Window {
    noplayoutLaunch: (identity: LaunchIdentity) => void;
    noplayoutDiag: () => void;
    v_noplayout: { serverNow: HostRuntime['serverNow'] };
  }
}
const { channel, role } = pageIdentity(location.search, location.pathname);
document.documentElement.dataset.role = role;
// TODO(M3): fill/key presentation filters and the public /out routes; see STATUS.md.
const stage = document.getElementById('layers')!;
const presentation = role === 'preview' ? 'preview' : 'program';
const loaderAdapters = browserAdapters(stage, presentation);
const loader = new GraphicLoader(loaderAdapters);
let runtime: HostRuntime | undefined;
const runtimeAdapters: RuntimeAdapters = { send: (m) => connection.send(m), create: (p) => loader.create(p), now: () => performance.now(), presentation };
const connection = new HostConnection({ channel, role, origin: location.origin,
  onOpen() {
    runtime?.close();
    runtime = new HostRuntime(runtimeAdapters);
    runtime.startBeats();
  },
  onMessage(message, roundTripMs) { void runtime?.receive(message, roundTripMs).catch(() => connection.send({ type: 'PageError', text: 'Host action dispatch failed' })); },
  onDisconnect() { runtime?.close(); runtime = undefined; },
});
// CEF invokes this hook with execute_java_script after the page loads. Never read URL
// token/inc fields, and never use the public role string as an authority credential.
window.noplayoutLaunch = (identity) => connection.launch(identity);
// ADR 0178: the renderer calls this on the program page only when NOPLAYOUT_RENDERER_DIAG is on.
// Until then `diag` stays undefined on both adapters and no diagnostic code runs. Idempotent.
let diag: Diag | undefined;
window.noplayoutDiag = () => {
  if (diag) return;
  try {
    diag = startDiag(channel, role, stage);
    loaderAdapters.diag = diag; runtimeAdapters.diag = diag;
  } catch (e) { console.info(`noplayout-diag error ${e instanceof Error ? e.message : String(e)}`); }
};
window.v_noplayout = { serverNow: () => {
  if (!runtime) throw new Error('Host is disconnected');
  return runtime.serverNow();
} };
let raf = 0;
function frame() { runtime?.animationFrame(); raf = requestAnimationFrame(frame); }
raf = requestAnimationFrame(frame);
window.addEventListener('error', () => connection.send({ type: 'PageError', text: 'Graphic page error' }));
window.addEventListener('unhandledrejection', () => connection.send({ type: 'PageError', text: 'Unhandled graphic promise rejection' }));
window.addEventListener('pagehide', () => { cancelAnimationFrame(raf); runtime?.close(); connection.close(); }, { once: true });

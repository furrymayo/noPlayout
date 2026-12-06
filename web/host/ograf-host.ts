import { HostRuntime } from './runtime';
import { browserLoader } from './loader';
import { HostConnection, pageIdentity, type LaunchIdentity } from './connection';

export { HostRuntime } from './runtime';
export { GraphicLoader } from './loader';
export { HostConnection } from './connection';
export { ServerClock } from './clock';
export type * from './protocol';

declare global {
  interface Window {
    noplayoutLaunch: (identity: LaunchIdentity) => void;
    v_noplayout: { serverNow: HostRuntime['serverNow'] };
  }
}
const { channel, role } = pageIdentity(location.search, location.pathname);
document.documentElement.dataset.role = role;
// TODO(M3): fill/key presentation filters and the public /out routes; see STATUS.md.
const stage = document.getElementById('layers')!;
const presentation = role === 'preview' ? 'preview' : 'program';
const loader = browserLoader(stage, presentation);
let runtime: HostRuntime | undefined;
const connection = new HostConnection({ channel, role, origin: location.origin,
  onOpen() {
    runtime?.close();
    runtime = new HostRuntime({ send: (m) => connection.send(m), create: (p) => loader.create(p), now: () => performance.now(), presentation });
    runtime.startBeats();
  },
  onMessage(message, roundTripMs) { void runtime?.receive(message, roundTripMs).catch(() => connection.send({ type: 'PageError', text: 'Host action dispatch failed' })); },
  onDisconnect() { runtime?.close(); runtime = undefined; },
});
// CEF invokes this hook with execute_java_script after the page loads. Never read URL
// token/inc fields, and never use the public role string as an authority credential.
window.noplayoutLaunch = (identity) => connection.launch(identity);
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

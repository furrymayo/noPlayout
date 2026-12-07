// The app shell bridge (Tauri commands of `crates/noplayout-app`), with the plain-browser
// fallbacks of the vite dev loop. GAP-A commands (U0-engine) are called when they exist and
// report `false` when they do not, so the UI shows nothing for them rather than a dead control.

import { invoke } from '@tauri-apps/api/core';
import type { EngineStatus } from './types.ts';

export function inTauri(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

// The persistent engine credential never goes to browser storage. A transitional query
// token is consumed once and scrubbed before any asynchronous session work starts.
let devToken: string | null = null;

/** D-054 rotation: keep the new browser-dev credential in memory across status polls. The
 * desktop shell reads engine.token on its next poll (ADR 0136); never persist it here. */
export function adoptRotatedToken(token: string): void {
  if (!inTauri()) devToken = token;
}

export function devEngine(): { origin: string; token: string | null } {
  const env = (import.meta as unknown as { env?: Record<string, string | undefined> }).env ?? {};
  const origin = env.VITE_NOPLAYOUT_ORIGIN ?? 'http://127.0.0.1:8686';
  if (typeof window !== 'undefined') {
    const url = new URL(location.href);
    if (url.searchParams.has('token')) {
      devToken = url.searchParams.get('token') || null;
      url.searchParams.delete('token');
      history.replaceState(history.state, '', `${url.pathname}${url.search}${url.hash}`);
    }
    // Delete transitional entries even when one storage API is unavailable.
    try { localStorage.removeItem('noplayout.devToken'); } catch { /* storage denied */ }
    try { sessionStorage.removeItem('noplayout.devToken'); } catch { /* storage denied */ }
  }
  return { origin, token: devToken };
}

if (typeof window !== 'undefined' && !inTauri()) devEngine();

/** `engine_status`: the engine's mode, port, launch token and last health. */
export async function engineStatus(): Promise<EngineStatus> {
  if (inTauri()) {
    return invoke<EngineStatus>('engine_status');
  }
  const dev = devEngine();
  return { mode: 'attached', port: Number(new URL(dev.origin).port) || 80, health: null, error: null, token: dev.token };
}

async function tryInvoke(command: string, args?: Record<string, unknown>): Promise<boolean> {
  if (!inTauri()) return false;
  try {
    await invoke(command, args);
    return true;
  } catch {
    return false;
  }
}

/** GAP-A5: `navigator.clipboard` first; the shell's `copy_text` when the webview refuses. */
export async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return tryInvoke('copy_text', { text });
  }
}

/** GAP-A4: reveal a file or folder under the data dir in Finder / Explorer. */
export function revealPath(path: string): Promise<boolean> {
  return tryInvoke('reveal_path', { path });
}

/** GAP-A6: a second window on `index.html#/health?window=1`. */
export function openWindow(route: string): Promise<boolean> {
  return tryInvoke('open_window', { route });
}

/** GAP-A2: the machine's non-loopback IPv4 addresses for "API address". */
export async function lanAddresses(): Promise<string[]> {
  if (!inTauri()) return [];
  try {
    return await invoke<string[]>('lan_addresses');
  } catch {
    return [];
  }
}

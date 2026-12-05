// Opening NDI's pages (UI.md §0.5: "ndi.video ↗", "Get NDI Runtime from ndi.video ↗") in the
// system browser through the app shell; outside Tauri (vite dev) a plain window.open.

import { invoke } from '@tauri-apps/api/core';

export async function openExternal(url: string): Promise<void> {
  try {
    await invoke('open_ndi_link', { url });
  } catch {
    window.open(url, '_blank', 'noopener');
  }
}

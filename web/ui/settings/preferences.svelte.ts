// UI.md §4 General: saved UI size applies across every screen, not just while Settings is
// mounted. Settings is eagerly imported by App; the one observer therefore spans the session.
import { store } from '../lib/store.svelte.ts';
let stop: (() => void) | null = null;
export function startPreferences(): () => void {
  if (stop) return stop;
  const previous = document.documentElement.style.zoom;
  const dispose = $effect.root(() => {
    $effect(() => { document.documentElement.style.zoom = String(store.settings.document?.ui.uiScale ?? 1); });
  });
  stop = () => { dispose(); document.documentElement.style.zoom = previous; stop = null; };
  return stop;
}

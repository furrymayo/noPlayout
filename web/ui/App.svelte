<script lang="ts">
  // The app shell (ADR 0131 / ADR-E): hash routes, the top bar, the banner slot, the dialog and
  // toast layers, the one keyboard listener (ADR-D) and the engine session (store + events).
  // Settings and Health are full-page views; the store and the events socket stay mounted.
  import { onMount } from 'svelte';
  import { shellActions } from './lib/actions.svelte.ts';
  import { DEFAULT_BINDINGS, install, isFieldElement } from './lib/hotkeys.ts';
  import { startSession } from './lib/session.svelte.ts';
  import { store } from './lib/store.svelte.ts';
  import { cancelButton, closeDialog, ui } from './lib/ui.svelte.ts';
  import Health from './health/Health.svelte';
  import Playout from './playout/Playout.svelte';
  import Settings from './settings/Settings.svelte';
  import Setup from './setup/Setup.svelte';
  import Banners from './shell/banners/Banners.svelte';
  import Dialogs from './shell/Dialogs.svelte';
  import Toasts from './shell/Toasts.svelte';
  import TopBar from './shell/TopBar.svelte';
  import { type Route, parseHash } from './shell/router.ts';

  let route = $state<Route>(parseHash(location.hash));
  const healthWindow = $derived(route.screen === 'health' && route.window);

  onMount(() => {
    const onHash = () => (route = parseHash(location.hash));
    window.addEventListener('hashchange', onHash);
    const stopSession = startSession();
    const uninstall = install(window, {
      context: () => ({
        screen: route.screen,
        dialogOpen: ui.dialogs.length > 0,
        fieldFocused: isFieldElement(document.activeElement),
      }),
      get bindings() {
        return store.settings.document?.hotkeys.bindings ?? DEFAULT_BINDINGS;
      },
      get layout() {
        return store.settings.document?.hotkeys.layout ?? 'standard';
      },
      get takeIdKeys() {
        return store.document?.takeIdKeys ?? [];
      },
      get inEditMode() {
        return store.settings.document?.hotkeys.inEditMode ?? false;
      },
      onKey: (resolved, event) => {
        switch (resolved.kind) {
          case 'dialogClose': {
            const d = ui.dialogs[0];
            const c = d ? cancelButton(d) : null;
            if (d && c) closeDialog(d.id, { button: c.id });
            return;
          }
          case 'fieldCommit':
            (document.activeElement as HTMLElement | null)?.blur();
            shellActions.focusRundown?.();
            return;
          case 'fieldBlur':
            (document.activeElement as HTMLElement | null)?.blur();
            return;
          default:
            shellActions.key?.(resolved, event);
        }
      },
    });
    return () => {
      window.removeEventListener('hashchange', onHash);
      stopSession();
      uninstall();
    };
  });
</script>

<div class="app" class:window={healthWindow}>
  {#if !healthWindow}
    <TopBar />
    <Banners />
  {/if}
  <main>
    {#if route.screen === 'playout'}
      <Playout />
    {:else if route.screen === 'setup'}
      <Setup />
    {:else if route.screen === 'settings'}
      <Settings section={route.section} />
    {:else}
      <Health />
    {/if}
  </main>
  <Dialogs />
  <Toasts />
</div>

<style>
  .app {
    display: flex;
    flex-direction: column;
    height: 100vh;
  }
  main {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }
</style>

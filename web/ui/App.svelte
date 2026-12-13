<script lang="ts">
  // The app shell (ADR 0131 / ADR-E): hash routes, the top bar, the banner slot, the dialog and
  // toast layers, the one keyboard listener (ADR-D) and the engine session (store + events).
  // Settings and Health are full-page views; the store and the events socket stay mounted.
  import { onMount } from 'svelte';
  import { shellActions } from './lib/actions.svelte.ts';
  import { DEFAULT_BINDINGS, install, isFieldElement } from './lib/hotkeys.ts';
  import { startSession } from './lib/session.svelte.ts';
  import { store } from './lib/store.svelte.ts';
  import { uiTrace } from './lib/ui-trace.ts';
  import { installTabOrder } from './lib/tab-order.ts';
  import { closeDialog, modalOpen, ui } from './lib/ui.svelte.ts';
  import Edit from './edit/Edit.svelte';
  import Health from './health/Health.svelte';
  import Playout from './playout/PlayoutWorkspace.svelte';
  import Settings from './settings/Settings.svelte';
  import DataSources from './datasources/DataSources.svelte';
  import Setup from './setup/Setup.svelte';
  import Banners from './shell/banners/Banners.svelte';
  import Dialogs from './shell/Dialogs.svelte';
  import Toasts from './shell/Toasts.svelte';
  import TopBar from './shell/TopBar.svelte';
  import { dispatchKey } from './shell/keys.ts';
  import { type Route, parseHash } from './shell/router.ts';

  let route = $state<Route>(parseHash(location.hash));
  const healthWindow = $derived(route.screen === 'health' && route.window);

  onMount(() => {
    const onHash = () => (route = parseHash(location.hash));
    window.addEventListener('hashchange', onHash);
    const stopSession = startSession();
    uiTrace(`window ready (screen ${route.screen})`);
    const untab = installTabOrder(window, uiTrace);
    const uninstall = install(window, {
      trace: uiTrace,
      context: () => ({
        screen: route.screen,
        dialogOpen: modalOpen(),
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
        return false; // M5 never dispatches playout transport from Edit, even with old settings.
      },
      onKey: (resolved, event) =>
        dispatchKey(resolved, event, {
          actions: shellActions,
          topDialog: () => ui.dialogs[0] ?? null,
          closeDialog: (id, button) => closeDialog(id, { button }),
          blurActive: () => (document.activeElement as HTMLElement | null)?.blur(),
        }),
    });
    return () => {
      window.removeEventListener('hashchange', onHash);
      stopSession();
      untab();
      uninstall();
    };
  });
</script>

<div class="app" class:window={healthWindow}>
  {#if !healthWindow}
    <TopBar screen={route.screen} />
    <Banners />
  {/if}
  <main>
    {#if route.screen === 'playout'}
      <Playout />
    {:else if route.screen === 'edit'}
      <Edit />
    {:else if route.screen === 'setup'}
      <Setup />
    {:else if route.screen === 'datasources'}
      <DataSources />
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

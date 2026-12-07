<!-- Development-only fixture page; not an application entry or included in the build. -->
<script lang="ts">
  import TopBar from '../shell/TopBar.svelte';
  import Dialogs from '../shell/Dialogs.svelte';
  import Toasts from '../shell/Toasts.svelte';
  import Setup from './Setup.svelte';
  import Settings from '../settings/Settings.svelte';
  import Health from '../health/Health.svelte';
  import type { SettingsSection } from '../shell/router.ts';
  let { page, section }: { page: string; section: SettingsSection } = $props();
</script>
<div style="height:100vh;display:flex;flex-direction:column"><TopBar/><main style="flex:1;min-height:0">{#if page === 'setup'}<Setup/>{:else if page === 'settings'}<Settings {section}/>{:else}<Health/>{/if}</main><Dialogs/><Toasts/></div>

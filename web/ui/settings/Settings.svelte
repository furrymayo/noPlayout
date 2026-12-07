<script lang="ts">
  // U3 owns this screen (`m4/u3-setup-settings-health`). The stub is the page frame only:
  // nothing is drawn that is not built (UI.md §0.7). TODO(M4-U3): nav, sections, apply bar.
  import type { SettingsSection } from '../shell/router.ts';
  import Page from '../shell/Page.svelte';
  import { shell as W } from '../wording/shell.ts';

  interface Props {
    section: SettingsSection;
  }
  let { section }: Props = $props();
</script>

<Page title={W.PAGE_SETTINGS}>
  <span hidden data-section={section}></span>
</Page>

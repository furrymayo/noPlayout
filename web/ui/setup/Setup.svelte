<script lang="ts">
  // U3 owns the Output Setup wizard (`m4/u3-setup-settings-health`). The stub is the page
  // frame only (UI.md §0.7: nothing fake). TODO(M4-U3): Format → Channels → Outputs → Test.
  import Page from '../shell/Page.svelte';
  import { shell as W } from '../wording/shell.ts';
</script>

<Page title={W.PAGE_OUTPUT_SETUP} />

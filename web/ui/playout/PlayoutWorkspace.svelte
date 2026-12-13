<script lang="ts">
  // U1 owns the grid and transport; U2 supplies the approved right-column regions.
  import Playout from './Playout.svelte';
  import Monitors from './monitors/Monitors.svelte';
  import OnAirStrip from './strip/OnAirStrip.svelte';
  import DataPanel from './data/DataPanel.svelte';
  import VariablesPanel from './variables/VariablesPanel.svelte';
</script>

<Playout>
  {#snippet monitors()}<Monitors />{/snippet}
  {#snippet strip()}<OnAirStrip />{/snippet}
  {#snippet dataPanel()}<div class="data-panels"><DataPanel /><VariablesPanel /></div>{/snippet}
</Playout>
<style>
  .data-panels { display:flex; gap:12px; height:100%; min-height:0; }
  .data-panels :global([data-testid=data-panel]) { min-width:0; }
</style>

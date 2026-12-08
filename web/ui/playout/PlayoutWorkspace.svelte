<script lang="ts">
  // U1 owns the grid and transport; U2 supplies the approved right-column regions.
  import Playout from './Playout.svelte';
  import Monitors from './monitors/Monitors.svelte';
  import OnAirStrip from './strip/OnAirStrip.svelte';
  import DataPanel from './data/DataPanel.svelte';
</script>

<Playout>
  {#snippet monitors()}<Monitors />{/snippet}
  {#snippet strip()}<OnAirStrip />{/snippet}
  {#snippet dataPanel()}<DataPanel />{/snippet}
</Playout>

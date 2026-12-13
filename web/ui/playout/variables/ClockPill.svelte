<script lang="ts">
  import { clockTicker } from '../../lib/clock-ticker.ts';
  import { clockValueMs } from '../../lib/variable-format.ts';
  import { displayClock } from '../../lib/variable-labels.ts';
  import { serverNowUs } from '../../lib/variables.svelte.ts';
  import type { VariableView } from '../../lib/types.ts';
  let { variable }: { variable: Extract<VariableView, { type: 'clock' }> } = $props();
  let text = $state('');
  $effect(() => {
    const v = variable;
    const draw = (now: number) => displayClock(v, clockValueMs(v, now));
    if (v.running) return clockTicker.mount(draw, value => text = value);
    text = draw(serverNowUs());
  });
</script>
<span class="pill" class:running={variable.running}>{variable.running ? '▶' : '❚❚'} {text}</span>
<style>
  .pill { display:inline-block; padding:5px 10px; border:1px solid var(--border-strong); border-radius:6px; font-size:20px; font-weight:700; font-variant-numeric:tabular-nums; white-space:nowrap; }
  .running { background:var(--focus); color:var(--focus-ink); border-color:var(--focus); }
</style>

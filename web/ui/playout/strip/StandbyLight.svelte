<script lang="ts">
  // The standby light (UI.md §2.9 "Standby light", rev 4 p.6–p.8): the channel name, then a
  // chip with ● (neutral), ▲ (amber) or ○ (off) and the strip text; hover or focus opens the
  // card with the title, one line per timer, the fix once and the small editor line. Every
  // text comes from `standbyLight()` in `recovery.ts`.
  import type { StandbyLight } from './recovery.ts';

  let { light, channelName }: { light: StandbyLight; channelName: string } = $props();
  let open = $state(false);
</script>

<div class="standby" data-testid="standby-light" data-tone={light.tone}>
  <span class="channel">{channelName}</span>
  <button
    type="button"
    class="sby {light.tone}"
    aria-describedby="standby-card"
    onmouseenter={() => (open = true)}
    onmouseleave={() => (open = false)}
    onfocus={() => (open = true)}
    onblur={() => (open = false)}
    onclick={() => (open = !open)}
  >
    <span class="glyph">{light.glyph}</span>
    <span class="text">{light.text}</span>
  </button>
  {#if open}
    <div class="card" id="standby-card" role="tooltip" data-testid="standby-card">
      <div class="title" class:warn={light.tone === 'warn'}>{light.hover.title}</div>
      {#each light.hover.lines as line, i (i)}
        <p>{line}</p>
      {/each}
      {#if light.hover.small}<p class="small">{light.hover.small}</p>{/if}
    </div>
  {/if}
</div>

<style>
  .standby {
    position: relative;
    display: inline-flex;
    align-items: center;
    gap: 10px;
  }
  .channel {
    font-size: var(--size-small);
    color: var(--text-3);
  }
  .sby {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    height: 30px;
    padding: 0 12px;
    border-radius: var(--radius-control);
    border: 1px solid var(--border-strong);
    background: var(--surface-2);
    font-size: 14px;
    font-weight: 600;
    white-space: nowrap;
    color: var(--text);
  }
  .sby.warn {
    border-color: var(--warn);
    background: var(--warn-tint);
    color: var(--warn);
  }
  .sby.off {
    color: var(--text-2);
  }
  .sby.ok .glyph {
    color: var(--ok);
  }
  .sby.off .glyph {
    color: var(--off);
  }
  .card {
    position: absolute;
    right: 0;
    top: calc(100% + 10px);
    z-index: 30;
    width: 610px;
    padding: 16px 18px;
    background: var(--surface-2);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-panel);
    box-shadow: var(--dialog-shadow);
    font-size: 15px;
    line-height: 1.5;
    color: var(--text-2);
  }
  .title {
    font-size: 16px;
    font-weight: 700;
    color: var(--text);
    margin-bottom: 6px;
  }
  .title.warn {
    color: var(--warn);
  }
  p {
    margin: 0 0 8px;
  }
  .small {
    color: var(--text-3);
    font-size: 13.5px;
    margin: 0;
  }
</style>

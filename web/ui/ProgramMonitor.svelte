<script lang="ts">
  // Program monitor tile (UI.md rev 4 §2.2 "Program monitor" row): header
  // "PROGRAM · Main · renderer output", real output frames from
  // /ws/monitor/<channel>/program at 480 × 270, checkerboard behind them so alpha is visible.
  // The frame is what the NDI sender gets (the output process composites and encodes it).
  import { onMount } from 'svelte';
  import { programHeader } from './health.ts';
  import { MonitorClient } from './monitor.ts';

  let {
    channelId,
    channelName,
    origin,
    token,
  }: { channelId: string; channelName: string; origin: string; token: string | null } = $props();

  let canvas = $state<HTMLCanvasElement | null>(null);
  let noSignal = $state(true);
  let hasFrame = $state(false);

  async function draw(jpeg: ArrayBuffer): Promise<void> {
    if (!canvas) return;
    const bitmap = await createImageBitmap(new Blob([jpeg], { type: 'image/jpeg' }));
    try {
      const ctx = canvas.getContext('2d');
      if (!ctx) return;
      if (canvas.width !== bitmap.width || canvas.height !== bitmap.height) {
        canvas.width = bitmap.width;
        canvas.height = bitmap.height;
      }
      ctx.drawImage(bitmap, 0, 0);
      hasFrame = true;
      noSignal = false;
    } finally {
      bitmap.close();
    }
  }

  onMount(() => {
    const client = new MonitorClient({
      origin,
      channel: channelId,
      token,
      onFrame: draw,
      onNoSignal: () => {
        noSignal = true;
      },
      onDisconnected: () => {
        noSignal = true;
      },
    });
    return () => client.close();
  });
</script>

<section class="monitor" data-testid="program-monitor">
  <header class="header">{programHeader(channelName)}</header>
  <div class="frame">
    <canvas bind:this={canvas} width="480" height="270" class:hidden={!hasFrame}></canvas>
    {#if noSignal}
      <div class="overlay">No signal</div>
    {/if}
  </div>
</section>

<style>
  .monitor {
    display: inline-block;
    border-left: 4px solid #e0322e;
    background: #0f1115;
  }
  .header {
    color: #ff5a55;
    font-size: 12px;
    font-weight: 700;
    letter-spacing: 0.04em;
    padding: 6px 10px;
    text-transform: none;
  }
  .frame {
    position: relative;
    width: 480px;
    height: 270px;
    /* Checkerboard default (§2.2): 16 px squares, #666 / #999, like the output process. */
    background-color: #999;
    background-image:
      linear-gradient(45deg, #666 25%, transparent 25%, transparent 75%, #666 75%),
      linear-gradient(45deg, #666 25%, transparent 25%, transparent 75%, #666 75%);
    background-size: 32px 32px;
    background-position:
      0 0,
      16px 16px;
  }
  canvas {
    display: block;
    width: 480px;
    height: 270px;
  }
  canvas.hidden {
    visibility: hidden;
  }
  .overlay {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    color: #e8eaee;
    background: rgba(0, 0, 0, 0.45);
    font-size: 14px;
  }
</style>

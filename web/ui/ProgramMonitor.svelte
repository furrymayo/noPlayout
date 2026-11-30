<script lang="ts">
  // Program monitor tile (UI.md rev 4.1 §2.2 "Program monitor" row): header
  // "PROGRAM · Main · renderer output", real output frames from
  // /ws/monitor/<channel>/program at 480 × 270, checkerboard behind real frames so alpha is
  // visible. With no frames the tile is `--bg` (never the checkerboard): "Connecting to
  // Main's renderer…" for the first 3 s, then "No picture from Main's renderer" with the
  // monitor-only note and a Health button. Never "No signal". The frame is what the NDI sender
  // gets (the output process composites and encodes it).
  import { onMount } from 'svelte';
  import {
    MONITOR_CONNECTING_MS,
    MONITOR_HEALTH_BUTTON,
    monitorConnecting,
    monitorNoPicture,
    monitorNoPictureNote,
    programHeader,
  } from './health.ts';
  import { MonitorClient, type Picture, PictureState } from './monitor.ts';

  let {
    channelId,
    channelName,
    origin,
    token,
    showHealth = null,
  }: {
    channelId: string;
    channelName: string;
    origin: string;
    token: string | null;
    /** Scrolls to Health; absent where Health does not exist, and then there is no button. */
    showHealth?: (() => void) | null;
  } = $props();

  let canvas = $state<HTMLCanvasElement | null>(null);
  let picture = $state<Picture>('connecting');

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
    } finally {
      bitmap.close();
    }
  }

  onMount(() => {
    const state = new PictureState({
      onChange: (s) => {
        picture = s;
      },
      connectingMs: MONITOR_CONNECTING_MS,
    });
    const client = new MonitorClient({
      origin,
      channel: channelId,
      token,
      onFrame: async (jpeg) => {
        await draw(jpeg);
        state.frame();
      },
      onNoSignal: () => state.noSignal(),
      onDisconnected: () => state.disconnected(),
    });
    return () => {
      client.close();
      state.close();
    };
  });
</script>

<section class="monitor" data-testid="program-monitor">
  <header class="header">{programHeader(channelName)}</header>
  <div class="frame" class:empty={picture !== 'picture'} data-picture={picture}>
    <canvas bind:this={canvas} width="480" height="270" class:hidden={picture !== 'picture'}></canvas>
    {#if picture === 'connecting'}
      <div class="overlay">{monitorConnecting(channelName)}</div>
    {:else if picture === 'no-picture'}
      <div class="overlay">
        <div>{monitorNoPicture(channelName)}</div>
        <div class="note">{monitorNoPictureNote(channelName)}</div>
        {#if showHealth}
          <button type="button" onclick={showHealth}>{MONITOR_HEALTH_BUTTON}</button>
        {/if}
      </div>
    {/if}
  </div>
</section>

<style>
  .monitor {
    display: inline-block;
    border-left: 4px solid var(--tally-program);
    background: var(--bg);
  }
  .header {
    color: var(--tally-program);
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
    /* Checkerboard behind real frames only (§2.2): 16 px squares, #666 / #999, like the
       output process. */
    background-color: #999;
    background-image:
      linear-gradient(45deg, #666 25%, transparent 25%, transparent 75%, #666 75%),
      linear-gradient(45deg, #666 25%, transparent 25%, transparent 75%, #666 75%);
    background-size: 32px 32px;
    background-position:
      0 0,
      16px 16px;
  }
  .frame.empty {
    /* No frames arriving: the token's "empty monitor", never the checkerboard. */
    background: var(--bg);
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
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 0 24px;
    text-align: center;
    color: var(--text-2);
    font-size: 14px;
  }
  .note {
    font-size: 12px;
  }
  button {
    background: var(--surface-2);
    color: var(--text);
    border: 1px solid var(--border-strong);
    border-radius: 4px;
    padding: 4px 12px;
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }
</style>

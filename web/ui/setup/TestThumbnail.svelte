<script lang="ts">
  // A live thumbnail of one channel's program output on the Test step (UI.md §1.4 "Real
  // output frames"; ADR 0133 / ADR-G: one socket per visible tile, decoded with
  // `createImageBitmap`, drawn on a 480×270 canvas over the checkerboard).
  import { onMount } from 'svelte';
  import { MONITOR_CONNECTING_MS } from '../health.ts';
  import { wsOrigin } from '../lib/routes.ts';
  import { store } from '../lib/store.svelte.ts';
  import { MonitorClient, type Picture, PictureState } from '../monitor.ts';
  import { monitorConnecting, monitorNoPicture, monitorNoPictureNote } from '../health.ts';

  interface Props {
    channelId: string;
    channelName: string;
  }
  let { channelId, channelName }: Props = $props();

  let canvas = $state<HTMLCanvasElement | null>(null);
  let picture = $state<Picture>('connecting');

  let visible = $state(!document.hidden);
  onMount(() => {
    const changed = () => { visible = !document.hidden; };
    document.addEventListener('visibilitychange', changed);
    return () => document.removeEventListener('visibilitychange', changed);
  });
  $effect(() => {
    const origin = store.engine.origin;
    const token = store.engine.token;
    if (!origin || !canvas || !visible) return;
    const ctx = canvas.getContext('2d');
    const state = new PictureState({ onChange: (s) => (picture = s), connectingMs: MONITOR_CONNECTING_MS });
    const client = new MonitorClient({
      origin: wsOrigin(origin),
      channel: channelId,
      source: 'program',
      token,
      onFrame: async (jpeg) => {
        if (!ctx || !canvas) return;
        const bitmap = await createImageBitmap(new Blob([jpeg], { type: 'image/jpeg' }));
        ctx.clearRect(0, 0, canvas.width, canvas.height);
        ctx.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
        bitmap.close();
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

<div class="thumb checkerboard" data-testid="thumbnail-{channelId}">
  <canvas bind:this={canvas} width="480" height="270"></canvas>
  {#if picture !== 'picture'}
    <div class="overlay">{picture === 'no-picture' ? monitorNoPicture(channelName) : monitorConnecting(channelName)}{#if picture === 'no-picture'}<small>{monitorNoPictureNote(channelName)}</small>{/if}</div>
  {/if}
</div>

<style>
  .thumb {
    position: relative;
    aspect-ratio: 16 / 9;
    width: 100%;
    border-radius: var(--radius-panel);
    border: 1px solid var(--border);
    overflow: hidden;
    --checker-size: 16px;
  }
  canvas {
    display: block;
    width: 100%;
    height: 100%;
  }
  .overlay {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-2);
    font-size: var(--size-small);
  }
</style>

<script lang="ts">
  // Preview monitor (UI.md §2.2 "Preview monitor", §2.9 "Preview monitor", rev 4 p.6/p.9;
  // ADR 0133 / ADR-G): the cued item alone (D-007) from /ws/monitor/<ch>/preview, header
  // "PREVIEW 12 L3 · #11 Carter", footer "Takes to Layer 3 · replaces … on air". The source's
  // text frames drive the overlays: `restarting` → "⟳ Preview restarting…" (the cue is kept
  // and shown again when the new preview is up), `unavailable` → "Preview unavailable".
  // Nothing cued → "Nothing cued" on the empty tile. One socket while the tile is visible.
  import { onMount } from 'svelte';
  import { MonitorClient, type PreviewState } from '../../monitor.ts';
  import type { CuedEntry, OnAirEntry } from '../../lib/types.ts';
  import { recovery as R } from '../../wording/recovery.ts';
  import { strip as W } from '../../wording/strip.ts';
  import { previewFooter, previewHeader, whileVisible } from './monitors.ts';

  let {
    channelId,
    origin,
    token,
    cued,
    onAir,
  }: {
    channelId: string;
    /** `ws://127.0.0.1:<port>` */
    origin: string;
    token: string | null;
    cued: CuedEntry | undefined;
    onAir: OnAirEntry[];
  } = $props();

  let canvas = $state<HTMLCanvasElement | null>(null);
  let previewState = $state<PreviewState | null>(null);
  let previewOff = $state(false);
  let hasFrame = $state(false);

  const header = $derived(previewHeader(cued));
  const footer = $derived(previewFooter(cued, onAir));
  const overlay = $derived.by(() => {
    if (previewState === 'restarting') return 'restarting';
    if (previewState === 'unavailable') return 'unavailable';
    if (!cued) return 'nothing';
    return null;
  });

  async function draw(jpeg: ArrayBuffer, active: () => boolean): Promise<void> {
    if (!canvas) return;
    const bitmap = await createImageBitmap(new Blob([jpeg], { type: 'image/jpeg' }));
    try {
      if (!active() || !canvas) return;
      const ctx = canvas.getContext('2d');
      if (!ctx) return;
      if (canvas.width !== bitmap.width || canvas.height !== bitmap.height) {
        canvas.width = bitmap.width;
        canvas.height = bitmap.height;
      }
      ctx.drawImage(bitmap, 0, 0);
      hasFrame = true;
    } finally {
      bitmap.close();
    }
  }

  onMount(() =>
    whileVisible(() => {
      let active = true;
      previewState = null;
      hasFrame = false;
      const client = new MonitorClient({
        origin,
        channel: channelId,
        source: 'preview',
        token,
        onFrame: (jpeg) => draw(jpeg, () => active),
        onNoSignal: () => {},
        onState: (s, reason) => {
          previewOff = reason === 'off';
          previewState = s;
          if (s === 'restarting') hasFrame = false;
        },
        onDisconnected: () => {
          hasFrame = false;
        },
      });
      return () => { active = false; client.close(); };
    }),
  );
</script>

<section class="monitor pv" data-testid="preview-monitor" data-state={previewState ?? ''} data-overlay={overlay ?? ''}>
  <header class="header">
    <span class="tag">{W.PREVIEW_LABEL}</span>
    {#if header}
      <span class="num takeid">{header.takeId}</span>
      <span class="name">{header.name}</span>
    {/if}
  </header>
  <div class="frame checkerboard" class:empty={!hasFrame || overlay !== null}>
    <canvas bind:this={canvas} width="480" height="270" class:hidden={!hasFrame || overlay !== null}></canvas>
    {#if overlay === 'restarting'}
      <div class="overlay">
        <div class="big">{R.PREVIEW_RESTARTING}</div>
        <div class="note">{R.PREVIEW_RESTARTING_NOTE}</div>
      </div>
    {:else if overlay === 'unavailable'}
      {#if previewOff}
        <div class="overlay"><div class="plain">{R.PREVIEW_OFF}</div><div class="plain">{R.PREVIEW_OFF_HOW}</div></div>
      {:else}
        <div class="overlay"><div class="plain">{R.PREVIEW_UNAVAILABLE}</div></div>
      {/if}
    {:else if overlay === 'nothing'}
      <div class="overlay"><div class="plain">{W.NOTHING_CUED}</div></div>
    {/if}
  </div>
  <footer class="footer">{footer ?? ''}</footer>
</section>

<style>
  .monitor {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    background: var(--surface-1);
    border: 1px solid var(--border);
    border-top: 3px solid var(--tally-preview);
    border-radius: var(--radius-panel);
    overflow: hidden;
  }
  .header {
    height: var(--monitor-header);
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 0 12px;
    font-size: 15px;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
  }
  .tag {
    height: 24px;
    padding: 0 9px;
    border-radius: var(--radius-chip);
    display: inline-flex;
    align-items: center;
    font-size: 13px;
    font-weight: 800;
    letter-spacing: 0.09em;
    background: var(--tally-preview);
    color: var(--tally-preview-ink);
  }
  .takeid {
    font-weight: 700;
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .frame {
    position: relative;
    aspect-ratio: 16 / 9;
    width: 100%;
  }
  .frame.empty {
    background: #050607;
  }
  canvas {
    display: block;
    width: 100%;
    height: 100%;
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
    gap: 6px;
    padding: 0 24px;
    text-align: center;
  }
  .big {
    font-size: 19px;
    color: var(--text);
  }
  .note {
    font-size: 14.5px;
    color: var(--text-2);
  }
  .plain {
    font-size: 16px;
    color: var(--text-3);
  }
  .footer {
    height: var(--monitor-footer);
    display: flex;
    align-items: center;
    padding: 0 12px;
    font-size: var(--size-small);
    color: var(--text-2);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
</style>

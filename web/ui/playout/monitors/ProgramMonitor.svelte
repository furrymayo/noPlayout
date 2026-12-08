<script lang="ts">
  // Program monitor tile (UI.md rev 4.1 §2.2 "Program monitor", §2.5, §2.9; rev 4 p.6;
  // ADR 0133 / ADR-G): header "PROGRAM Main renderer output", real output frames from
  // /ws/monitor/<channel>/program at 480 × 270 over the checkerboard (nothing on air =
  // transparent frames, no text). With no frames the tile is `--bg`: "Connecting to Main's
  // renderer…" for the first 3 s, then "No picture from Main's renderer" with the monitor-only
  // note and a Health button. Never "No signal". DOM overlays over the canvas: the amber cold
  // restore ("Renderer restarted, restoring graphics…") and the red "Renderer can't draw"
  // (wins over everything). The ⋯ menu is not shown at M4 (plan GAP-M1/M2, STATUS TODO(M5)).
  // The frame is what the NDI sender gets (the output process composites and encodes it).
  import { onMount } from 'svelte';
  import {
    MONITOR_CONNECTING_MS,
    MONITOR_HEALTH_BUTTON,
    monitorConnecting,
    monitorNoPicture,
    monitorNoPictureNote,
  } from '../../health.ts';
  import { MonitorClient, type Picture, PictureState } from '../../monitor.ts';
  import { recovery as R } from '../../wording/recovery.ts';
  import { strip as W } from '../../wording/strip.ts';
  import type { ProgramOverlay } from '../strip/recovery.ts';
  import { whileVisible } from './monitors.ts';

  let {
    channelId,
    channelName,
    origin,
    token,
    overlay = null,
    showHealth = null,
  }: {
    channelId: string;
    channelName: string;
    /** `ws://127.0.0.1:<port>` */
    origin: string;
    token: string | null;
    /** `programOverlay(recovery)`: cold restore in progress, or the renderer can't draw. */
    overlay?: ProgramOverlay;
    /** Opens Health; absent where Health does not exist, and then there is no button. */
    showHealth?: (() => void) | null;
  } = $props();

  let canvas = $state<HTMLCanvasElement | null>(null);
  let picture = $state<Picture>('connecting');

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
    } finally {
      bitmap.close();
    }
  }

  onMount(() =>
    whileVisible(() => {
      let active = true;
      picture = 'connecting';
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
          await draw(jpeg, () => active);
          if (active) state.frame();
        },
        onNoSignal: () => state.noSignal(),
        onDisconnected: () => state.disconnected(),
      });
      return () => {
        active = false;
        client.close();
        state.close();
      };
    }),
  );
</script>

<section class="monitor pg" data-testid="program-monitor" data-picture={picture} data-overlay={overlay ?? ''}>
  <header class="header">
    <span class="tag">{W.PROGRAM_LABEL}</span>
    <span class="name">{channelName}</span>
    <span class="sub">{W.PROGRAM_SUB}</span>
  </header>
  <div class="frame checkerboard" class:empty={picture !== 'picture'}>
    <canvas bind:this={canvas} width="480" height="270" class:hidden={picture !== 'picture'}></canvas>
    {#if !overlay && picture === 'connecting'}
      <div class="overlay">{monitorConnecting(channelName)}</div>
    {:else if !overlay && picture === 'no-picture'}
      <div class="overlay">
        <div>{monitorNoPicture(channelName)}</div>
        <div class="note">{monitorNoPictureNote(channelName)}</div>
        {#if showHealth}
          <button type="button" onclick={showHealth}>{MONITOR_HEALTH_BUTTON}</button>
        {/if}
      </div>
    {/if}
    {#if overlay === 'cantDraw'}
      <div class="banner error" data-testid="cant-draw">
        <span class="light error">!</span>
        <span>{R.CANT_DRAW(channelName)}</span>
        {#if showHealth}
          <button type="button" class="link" onclick={showHealth}>{R.HEALTH_BUTTON}</button>
        {/if}
      </div>
    {:else if overlay === 'restoring'}
      <div class="banner warn" data-testid="cold-restore">
        <span>⟳ {R.COLD_RESTORE}</span>
      </div>
    {/if}
  </div>
  <footer class="footer">{W.PROGRAM_FOOTER}</footer>
</section>

<style>
  .monitor {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    background: var(--surface-1);
    border: 1px solid var(--border);
    border-top: 3px solid var(--tally-program);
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
    background: var(--tally-program);
    color: var(--tally-program-ink);
  }
  .sub {
    font-weight: 500;
    font-size: 13px;
    color: var(--text-3);
  }
  .frame {
    position: relative;
    aspect-ratio: 16 / 9;
    width: 100%;
  }
  .frame.empty {
    /* No frames arriving: the token's "empty monitor", never the checkerboard. */
    background: var(--bg);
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
    gap: 8px;
    padding: 0 24px;
    text-align: center;
    color: var(--text-2);
    font-size: 14px;
  }
  .note {
    font-size: 12px;
  }
  .banner {
    position: absolute;
    left: 12px;
    right: 12px;
    top: 12px;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    border-radius: var(--radius-control);
    font-size: 14px;
    color: var(--text);
  }
  .banner.error {
    background: rgba(42, 19, 18, 0.92);
    border: 1px solid var(--error);
  }
  .banner.warn {
    background: rgba(42, 31, 14, 0.92);
    border: 1px solid var(--warn);
    color: var(--warn);
  }
  .banner .link {
    color: var(--text);
  }
  .footer {
    height: var(--monitor-footer);
    display: flex;
    align-items: center;
    padding: 0 12px;
    font-size: var(--size-small);
    color: var(--text-3);
  }
</style>

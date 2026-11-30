<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { onMount } from 'svelte';
  import HealthPanel from './HealthPanel.svelte';
  import ProgramMonitor from './ProgramMonitor.svelte';
  import { ABOUT_NDI, NDI_SITE, type EngineStatus, channels, statusLine } from './health.ts';
  import { openExternal } from './links.ts';

  // M0 status line from GET /api/v1/health, polled once a second, plus the M2 surfaces
  // (UI.md rev 4, M2-D8): the Program monitor tile, the Health channel block with the NDI
  // runtime box, and the About wording. The Playout screen, menus and settings are M4.
  let status = $state<EngineStatus | null>(null);
  let failure = $state<string | null>(null);

  async function poll() {
    try {
      status = await invoke<EngineStatus>('engine_status');
      failure = null;
    } catch (e) {
      failure = String(e);
    }
  }

  onMount(() => {
    poll();
    const timer = setInterval(poll, 1000);
    return () => clearInterval(timer);
  });

  const detail = $derived(
    failure ?? status?.error ?? status?.health?.renderer.detail ?? null,
  );
  const health = $derived(status?.health ?? null);
  const first = $derived(channels(health)[0] ?? null);
  const origin = $derived(status ? `ws://127.0.0.1:${status.port}` : null);
  const token = $derived(status?.token ?? null);

  async function checkAgain() {
    await invoke('ndi_check_again');
    await poll();
  }
</script>

<main>
  <h1>noPlayout</h1>
  <p class="status" data-testid="status">
    {status ? statusLine(status) : 'Engine: connecting…'}
  </p>
  {#if detail}
    <p class="detail">{detail}</p>
  {/if}
  {#if status?.health}
    <p class="meta">
      Engine {status.health.engine.version} on port {status.port}
      ({status.mode === 'attached' ? 'already running' : 'started by this app'})
      {#if status.health.renderer.chromium_version}
        · Chromium {status.health.renderer.chromium_version}
      {/if}
    </p>
  {/if}

  {#if first && origin}
    {#key `${first.id}:${token ?? ''}`}
      <ProgramMonitor channelId={first.id} channelName={first.name} {origin} {token} />
    {/key}
  {/if}

  {#if health}
    <HealthPanel {health} {checkAgain} />
  {/if}

  <footer class="about">
    {ABOUT_NDI}
    <button type="button" class="link" onclick={() => openExternal(NDI_SITE)}>ndi.video ↗</button>
  </footer>
</main>

<style>
  :global(html, body) {
    margin: 0;
    height: 100%;
    background: #16191f;
    color: #e8eaee;
    font-family: system-ui, -apple-system, 'Segoe UI', sans-serif;
  }
  main {
    padding: 24px 32px 32px;
  }
  h1 {
    margin: 0 0 16px;
    font-size: 22px;
    font-weight: 600;
  }
  .status {
    font-size: 18px;
    margin: 0 0 8px;
  }
  .detail {
    color: #ffb4a8;
    margin: 0 0 8px;
  }
  .meta {
    color: #9aa3b2;
    font-size: 13px;
    margin: 0 0 20px;
  }
  .about {
    margin-top: 32px;
    padding-top: 12px;
    border-top: 1px solid #262a33;
    color: #9aa3b2;
    font-size: 12px;
  }
  button.link {
    background: none;
    border: none;
    padding: 0 0 0 6px;
    color: #7fb4ff;
    text-decoration: underline;
    font: inherit;
    cursor: pointer;
  }
</style>

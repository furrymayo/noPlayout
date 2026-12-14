<script lang="ts">
  // The shell's top bar (UI.md §0.2, rev 4 p.6; ADR 0131): mode switch (Playout only, G2 a),
  // show menu, one output light per channel with hover and red reason, the engine's state,
  // ⚙ menu and the clock. Everything shown is derived from the store (`health`, `settings`,
  // `playout`, `engine`, `link`); the bar never derives on-air state from its own requests.
  import { onMount } from 'svelte';
  import { runtimeMissing } from '../health.ts';
  import { call } from '../lib/api.ts';
  import { copyText } from '../lib/app.ts';
  import { linkInfo } from '../lib/session.svelte.ts';
  import { channelIds, channelName, store } from '../lib/store.svelte.ts';
  import { clock } from '../lib/time.ts';
  import type { DiagnosticsBundle } from '../lib/types.ts';
  import { toast } from '../lib/ui.svelte.ts';
  import { shell as W } from '../wording/shell.ts';
  import { datasourcesW as D } from '../wording/datasources.ts';
  import { MODES } from './modes.ts';
  import { hrefFor, navigate } from './router.ts';
  import ShowMenu from './ShowMenu.svelte';
  import { channelLights } from './lights.ts';

  interface Props {
    /** Injected clock for tests. */
    now?: () => Date;
    screen?: string;
  }
  let { now = () => new Date(), screen = 'playout' }: Props = $props();
  const onAir = $derived(Object.values(store.playout?.channels ?? {}).reduce((n, ch) => n + ch.onAir.length, 0));

  let time = $state(new Date(0));
  onMount(() => {
    time = now();
    const t = setInterval(() => (time = now()), 250);
    return () => clearInterval(t);
  });

  const hour24 = $derived(store.settings.document?.ui.clock24h ?? true);
  const lights = $derived(
    channelLights({
      ids: channelIds(store),
      name: (id) => channelName(id, store),
      health: store.health,
      degraded: store.settings.status?.degraded ?? [],
    }),
  );
  const runtimeGone = $derived(runtimeMissing(store.health) !== null);

  /** The bar's engine line: starting, not answering, stopped, or another window owns it. */
  const engineLine = $derived.by(() => {
    const e = store.engine.state;
    if (e === 'tokenRequired') return { tone: 'warn', text: W.ENGINE_TOKEN_REQUIRED, hover: '' };
    if (e === 'stopped') return { tone: 'error', text: W.ENGINE_STOPPED, hover: store.engine.error ?? '' };
    if (e === 'attachedNoToken') return { tone: 'warn', text: W.ENGINE_ATTACHED_NO_TOKEN, hover: '' };
    if (e === 'starting' || linkInfo.reason === 'starting') return { tone: 'off', text: W.ENGINE_STARTING, hover: '' };
    if (e === 'unreachable' || store.link === 'stale' || (store.link === 'connecting' && linkInfo.reason !== 'ok' && linkInfo.reason !== 'noUrl'))
      return { tone: 'error', text: W.ENGINE_NOT_ANSWERING, hover: W.ENGINE_NOT_ANSWERING_HOVER };
    return null;
  });

  let gearOpen = $state(false);

  async function copyDiagnostics() {
    gearOpen = false;
    try {
      const r = await call<DiagnosticsBundle>('diagnostics');
      const ok = await copyText(JSON.stringify(r.body, null, 2));
      toast(ok ? W.DIAGNOSTICS_COPIED : W.DIAGNOSTICS_COPY_FAILED, { tone: ok ? 'ok' : 'error' });
    } catch (e) {
      toast(e instanceof Error ? e.message : W.DIAGNOSTICS_COPY_FAILED, { tone: 'error' });
    }
  }

  function go(href: string) {
    gearOpen = false;
    location.hash = href;
  }
</script>

<header class="topbar" data-testid="topbar">
  <div class="modes" role="group" aria-label={W.MODE_LABEL}>
    {#each MODES as mode (mode)}
      <button type="button" class="mode" class:on={screen === mode} data-testid="mode-{mode}" aria-pressed={screen === mode} onclick={() => navigate({ screen: mode })}>{mode === 'playout' ? W.MODE_PLAYOUT : W.MODE_EDIT}</button>
    {/each}
  </div>

  <ShowMenu />

  <div class="lights" data-testid="lights">
    {#each lights as light (light.id)}
      <div class="output-light">
      <button
        type="button"
        class="light-button"
        title={light.hover}
        aria-describedby="output-hover-{light.id}"
        data-testid="light-{light.id}"
        data-tone={light.tone}
        onclick={() => navigate({ screen: 'health', window: false })}
      >
        <span class="light {light.tone}">{light.tone === 'error' ? '!' : ''}</span>
        <span class="light-name">{light.name}</span>
        {#if light.reason}
          <span class="reason">· {light.reason}</span>
        {/if}
      </button>
      <div class="output-hover" role="tooltip" id="output-hover-{light.id}" data-testid="output-hover-{light.id}">
        {#each light.outputs as output, i (i)}
          <div class="output-row" data-output>
            <span class="light {output.tone}" data-tone={output.tone} aria-hidden="true">{output.tone === 'error' || output.tone === 'warn' ? output.glyph : ''}</span>
            <span>{output.label}</span>
            <span>{output.status}</span>
          </div>
        {/each}
        {#if light.outputs.length === 0}<span>{light.hover}</span>{/if}
      </div>
      </div>
    {/each}
    {#if runtimeGone && lights.length === 0}
      <span class="reason">{W.LIGHT_RUNTIME_MISSING}</span>
    {/if}
  </div>

  {#if screen === 'edit' && onAir > 0}<span class="on-air" data-testid="edit-on-air">{onAir} ON AIR</span>{/if}
  <div class="spacer"></div>

  {#if engineLine}
    <span class="engine {engineLine.tone}" title={engineLine.hover} data-testid="engine-line">{engineLine.text}</span>
  {/if}

  <div class="gear">
    <button
      type="button"
      class="quiet gear-button"
      aria-label={W.GEAR_MENU_LABEL}
      aria-haspopup="menu"
      aria-expanded={gearOpen}
      onclick={() => (gearOpen = !gearOpen)}>⚙</button
    >
    {#if gearOpen}
      <div class="scrim-clear" onclick={() => (gearOpen = false)} aria-hidden="true"></div>
      <div class="menu" role="menu" data-testid="gear-menu">
        <button type="button" role="menuitem" onclick={() => go(hrefFor({ screen: 'settings', section: 'general' }))}>{W.GEAR_SETTINGS}</button>
        <button type="button" role="menuitem" onclick={() => go(hrefFor({ screen: 'datasources' }))}>{D.TITLE}</button>
        <button type="button" role="menuitem" onclick={() => go(hrefFor({ screen: 'health', window: false }))}>{W.GEAR_HEALTH}</button>
        <button type="button" role="menuitem" onclick={() => go(hrefFor({ screen: 'setup' }))}>{W.GEAR_OUTPUT_SETUP}</button>
        <button type="button" role="menuitem" onclick={copyDiagnostics}>{W.GEAR_COPY_DIAGNOSTICS}</button>
        <button type="button" role="menuitem" onclick={() => go(hrefFor({ screen: 'settings', section: 'about' }))}>{W.GEAR_ABOUT}</button>
      </div>
    {/if}
  </div>

  <time class="clock num" data-testid="clock">{clock(time, hour24)}</time>
</header>

<style>
  .topbar {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    height: var(--topbar-height);
    flex: 0 0 var(--topbar-height);
    padding: 0 var(--space-4);
    background: var(--surface-1);
    border-bottom: 1px solid var(--border);
    position: relative;
    z-index: 5;
  }
  .modes {
    display: flex;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-control);
    padding: 2px;
  }
  .on-air { background: var(--tally-program); color: white; border-radius: var(--radius-chip); padding: 4px 8px; font-size: var(--size-label); font-weight: 700; white-space: nowrap; }
  .mode {
    background: transparent;
    border: 0;
    height: 28px;
    padding: 2px 10px;
    border-radius: var(--radius-chip);
    font-size: var(--size-label);
    font-weight: 700;
    letter-spacing: var(--tracking-label);
    color: var(--text-2);
  }
  .mode.on {
    background: var(--surface-3);
    color: var(--text);
  }
  .lights {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }
  .output-light { position: relative; }
  .output-hover {
    display: none;
    position: absolute;
    top: 100%;
    left: 0;
    z-index: 11;
    min-width: max-content;
    padding: var(--space-3);
    gap: var(--space-2);
    background: var(--surface-2);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-panel);
    font-size: var(--size-small);
  }
  .output-light:hover .output-hover,
  .output-light:focus-within .output-hover { display: grid; }
  .output-row { display: flex; align-items: center; gap: var(--space-2); }
  .light-button {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: auto;
    padding: 4px 6px;
    border: none;
    background: none;
    color: var(--text-2);
    font-size: var(--size-small);
  }
  .light-button:hover {
    background: var(--surface-3);
  }
  .light-button[data-tone='error'] .light-name {
    color: var(--text);
  }
  .reason {
    color: var(--error);
  }
  .spacer {
    flex: 1;
  }
  .engine {
    font-size: var(--size-small);
    font-weight: 600;
  }
  .engine.error {
    color: var(--error);
  }
  .engine.warn {
    color: var(--warn);
  }
  .engine.off {
    color: var(--text-2);
  }
  .gear {
    position: relative;
  }
  .gear-button {
    font-size: 18px;
    width: var(--control-height);
    padding: 0;
  }
  .scrim-clear {
    position: fixed;
    inset: 0;
  }
  .menu {
    position: absolute;
    right: 0;
    top: calc(100% + 4px);
    min-width: 200px;
    display: flex;
    flex-direction: column;
    padding: var(--space-1);
    background: var(--surface-2);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-panel);
    z-index: 10;
  }
  .menu button {
    height: var(--control-height);
    border: none;
    background: none;
    text-align: left;
    font-size: var(--size-body);
    padding: 0 var(--space-3);
  }
  .menu button:hover {
    background: var(--surface-3);
  }
  .clock {
    font-size: var(--size-clock);
    font-weight: 600;
  }
</style>

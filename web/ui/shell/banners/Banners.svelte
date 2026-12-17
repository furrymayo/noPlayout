<script lang="ts">
  // The banner slot under the top bar (UI.md §2.6 items 2–3, §4.1 rows 7–8; ADR 0131):
  // settings rejected, written by a newer noPlayout, settings not fully applied; the migrated
  // toast fires once from here too. All derived from `store.settings.status`.
  import { onMount } from 'svelte';
  import { checkAllWebImages, startMediaNotices } from '../../lib/media.svelte.ts';
  import { summaryBanner } from '../../lib/media.ts';
  import { mediaW as MW } from '../../wording/media.ts';
  import { ApiError, call } from '../../lib/api.ts';
  import { copyText, revealPath } from '../../lib/app.ts';
  import { store } from '../../lib/store.svelte.ts';
  import { when } from '../../lib/time.ts';
  import type { ApplyResult, DiagnosticsBundle } from '../../lib/types.ts';
  import { openDialog, toast } from '../../lib/ui.svelte.ts';
  import { shell as W } from '../../wording/shell.ts';
  import { navigate } from '../router.ts';
  import { bannersFor } from './banners.ts';

  let { showMedia = true }: { showMedia?: boolean } = $props();
  onMount(startMediaNotices);
  let dismissedRejected = $state(false);
  let migratedShown = $state(false);

  const status = $derived(store.settings.status);
  const banners = $derived(bannersFor(status, { dismissedRejected }));

  $effect(() => {
    const m = status?.migrated;
    if (m && !migratedShown) {
      migratedShown = true;
      const version = store.health?.engine.version ?? '';
      toast(W.TOAST_MIGRATED(version), {
        ms: 15000,
        action: m.backupFile ? { label: W.TOAST_MIGRATED_SHOW_BACKUP, run: () => void revealPath(m.backupFile) } : undefined,
      });
    }
  });

  async function details(lines: string[]) {
    const r = await openDialog({
      title: W.DETAILS_TITLE,
      body: lines,
      buttons: [
        { id: 'copy', label: W.DETAILS_COPY },
        { id: 'close', label: W.BUTTON_CLOSE, isDefault: true },
      ],
      cancelId: 'close',
    });
    if (r.button === 'copy') {
      try {
        const d = await call<DiagnosticsBundle>('diagnostics');
        const ok = await copyText(JSON.stringify(d.body, null, 2));
        toast(ok ? W.DIAGNOSTICS_COPIED : W.DIAGNOSTICS_COPY_FAILED, { tone: ok ? 'ok' : 'error' });
      } catch (e) {
        toast(e instanceof ApiError ? e.title : W.DIAGNOSTICS_COPY_FAILED, { tone: 'error' });
      }
    }
  }

  function applied(result: ApplyResult) {
    if (result.warnings.length) {
      // The engine supplies UI.md §4.1 rows 4/5 verbatim; a committed save is not undone.
      for (const warning of result.warnings) toast(warning.message, { tone: 'warn' });
    } else toast(W.TOAST_REAPPLIED);
  }

  async function replaceNewer() {
    const r = await openDialog({
      title: W.NEWER_CONFIRM_TITLE,
      body: [W.NEWER_CONFIRM_BODY],
      buttons: [
        { id: 'cancel', label: W.BUTTON_CANCEL, isDefault: true },
        { id: 'replace', label: W.NEWER_CONFIRM_BUTTON },
      ],
      cancelId: 'cancel',
    });
    if (r.button !== 'replace') return;
    try {
      const result = await call<ApplyResult>('settingsReplaceNewer', { ifMatch: store.settings.rev ?? 0 });
      applied(result.body);
    } catch (e) {
      toast(e instanceof ApiError ? (e.detail ?? e.title) : String(e), { tone: 'error' });
    }
  }

  async function reapply() {
    try {
      const result = await call<ApplyResult>('settingsReapply');
      applied(result.body);
    } catch (e) {
      toast(e instanceof ApiError ? (e.detail ?? e.title) : String(e), { tone: 'error' });
    }
  }
</script>

{#each banners as b (b.kind)}
  <div class="banner {b.tone}" role="status" data-testid="banner-{b.kind}">
    <span class="glyph light {b.tone === 'error' ? 'error' : 'warn'}">{b.tone === 'error' ? '!' : ''}</span>
    <p>
      {#if b.title}<strong>{b.title}</strong>{/if}
      {b.text}
    </p>
    <div class="actions">
      {#if b.kind === 'degraded'}
        <button type="button" onclick={reapply}>{W.BANNER_DEGRADED_REAPPLY}</button>
      {/if}
      {#if b.kind === 'rejected' || b.kind === 'degraded'}
        <button type="button" onclick={() => navigate({ screen: 'settings', section: 'outputs' })}>{W.BANNER_OPEN_SETTINGS}</button>
        <button type="button" onclick={() => details(b.details)}>{W.BANNER_DETAILS}</button>
      {/if}
      {#if b.kind === 'rejected'}
        <button type="button" onclick={() => (dismissedRejected = true)}>{W.BANNER_DISMISS}</button>
      {/if}
      {#if b.kind === 'newer'}
        <button type="button" onclick={replaceNewer}>{W.BANNER_NEWER_REPLACE}</button>
      {/if}
    </div>
  </div>
{/each}

{#if showMedia && store.mediaBanner}
  <div class="banner warn" role="status" data-testid="banner-media">
    <span class="glyph light warn" aria-hidden="true"></span>
    <p>{summaryBanner(store.mediaBanner)}</p>
    <div class="actions"><button type="button" onclick={() => void checkAllWebImages()}>{MW.CHECK_ALL}</button><button type="button" onclick={() => store.mediaBanner = null}>{MW.LATER}</button></div>
  </div>
{/if}

<style>
  .banner {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-4);
    border-bottom: 1px solid var(--border);
    font-size: var(--size-body);
  }
  .banner.warn {
    background: var(--warn-tint);
  }
  .banner.error {
    background: var(--error-tint);
  }
  .glyph {
    flex: none;
  }
  p {
    flex: 1;
    margin: 0;
  }
  .actions {
    display: flex;
    gap: var(--space-2);
    flex: none;
  }
</style>

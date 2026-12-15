<script lang="ts">
  import { onMount } from 'svelte';
  import { store } from '../../../lib/store.svelte.ts';
  import { copyDetails, copyUrl, fieldMedia, mediaStatus, normalizeWebAddress } from '../../../lib/media.ts';
  import { allowWebImage, refreshWebImage, startMediaNotices, usePreviousImage } from '../../../lib/media.svelte.ts';
  import type { MediaEntry } from '../../../lib/types.ts';
  import { mediaW as W } from '../../../wording/media.ts';
  let { itemId, fieldKey, label, value }: { itemId: string; fieldKey: string; label: string; value: unknown } = $props();
  const found = $derived(fieldMedia(store.media?.media ?? [], itemId, fieldKey, value));
  // The entry debounce / first list read has no result yet. Never borrow a different field's copy.
  const entry = $derived<MediaEntry>(found ?? { url: normalizeWebAddress(value)!, state: 'notSaved', category: null, copy: null, checkedAt: null, previous: null, approvalHost: null, blanked: false, changedAtOpen: false, large: false, pinLimit: false, items: [itemId], fields: [] });
  const hold = $derived(entry.fields?.find(f => f.item === itemId && f.key === fieldKey)?.onAir ?? null);
  const status = $derived(mediaStatus(entry, hold));
  const src = $derived(copyUrl(entry.copy?.src, store.engine.origin));
  const newer = $derived(!!entry.previous && entry.previous.fetchedAt > (entry.copy?.fetchedAt ?? entry.previous.fetchedAt));
  let working = $state(false);
  onMount(startMediaNotices);
  async function run(action: () => Promise<void>) { if (working) return; working = true; try { await action(); } finally { working = false; } }
</script>
<div class="media-status" data-testid="media-status" data-tone={status.tone}>
  {#if src && entry.copy}<img {src} height="24" loading="lazy" alt="" title={copyDetails(entry.copy, entry.checkedAt)} />{/if}
  <div class="lines">
    <div class="state {status.tone}"><span aria-hidden="true">{status.glyph}</span> <span data-testid="media-reason" title={status.help || undefined}>{status.text}</span></div>
    {#if status.second}<div class="second" class:error={status.secondTone === 'error'}>{#if status.secondTone === 'error'}<span aria-hidden="true">● !</span>{' '}{:else if !hold}<span aria-hidden="true">▲ </span>{/if}{status.second}</div>{/if}
  </div>
  <div class="actions">
    {#if entry.category === 'lanNotApproved'}<button class="link-btn" type="button" disabled={working} onclick={() => void run(() => allowWebImage(entry, label))}>{W.ALLOW}</button>{/if}
    {#if entry.previous}<button class="link-btn" type="button" disabled={working} onclick={() => void run(() => usePreviousImage(entry, label, itemId))}>{newer ? W.NEWER : W.PREVIOUS}</button>{/if}
    {#if entry.category !== 'blockedAddress'}<button class="link-btn" type="button" disabled={working || entry.state === 'fetching'} onclick={() => void run(() => refreshWebImage(entry, label, itemId))}>{W.REFRESH}</button>{/if}
  </div>
</div>
<style>
  .media-status { display:flex; align-items:flex-start; gap:var(--space-2); flex-wrap:wrap; margin-top:4px; font-size:var(--size-small); min-width:0; }
  img { height:24px; max-width:48px; object-fit:contain; flex:none; }
  .lines { flex:1 1 220px; min-width:0; overflow-wrap:anywhere; }
  .ok { color:var(--ok); } .warn,.second { color:var(--warn); } .error { color:var(--error); } .muted { color:var(--text-2); }
  .actions { display:flex; gap:var(--space-2); flex-wrap:wrap; margin-left:auto; }
  .link-btn { padding:0; height:auto; min-height:24px; border:0; background:none; color:var(--text-2); font-size:var(--size-small); text-align:left; }
  .link-btn:hover { text-decoration:underline; } .link-btn:disabled { color:var(--text-3); cursor:default; text-decoration:none; }
</style>

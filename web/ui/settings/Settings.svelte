<script module lang="ts">
  import { startPreferences } from './preferences.svelte.ts';
  if (typeof document !== 'undefined') startPreferences();
</script>
<script lang="ts">
  // One local document and ETag for all sections. Only a committed PUT makes it saved;
  // controller edits never overwrite this window's dirty draft (ADR 0129, 0134).
  import { untrack } from 'svelte';
  import { ApiError, call } from '../lib/api.ts';
  import { revealPath } from '../lib/app.ts';
  import { fetchSettings } from '../lib/session.svelte.ts';
  import { store, channelName } from '../lib/store.svelte.ts';
  import type { ApplyResult, FieldError, Settings as Document } from '../lib/types.ts';
  import { openDialog, toast } from '../lib/ui.svelte.ts';
  import Page from '../shell/Page.svelte';
  import { navigate, SETTINGS_SECTIONS, type SettingsSection } from '../shell/router.ts';
  import { settings as W } from '../wording/settings.ts';
  import { datasourcesW as D } from '../wording/datasources.ts';
  import { errors as WE } from '../wording/errors.ts';
  import ApplyBar from './ApplyBar.svelte';
  import OutcomeBar from './OutcomeBar.svelte';
  import General from './General.svelte';
  import Outputs from './Outputs.svelte';
  import Hotkeys from './Hotkeys.svelte';
  import Remote from './Remote.svelte';
  import Other from './Other.svelte';
  import { changedPaths, countChanges, rebaseDraft, outcomeFor, confirmSpec, appliedToasts, runningNowLine, type Outcome } from './draft.ts';
  import { validateSettings } from './validate.ts';
  import './settings.css';
  let { section }: { section: SettingsSection } = $props();
  const labels: Record<SettingsSection, string> = { general: W.NAV_GENERAL, outputs: W.NAV_OUTPUTS, hotkeys: W.NAV_HOTKEYS, remote: W.NAV_REMOTE, storage: W.NAV_STORAGE, diagnostics: W.NAV_DIAGNOSTICS, about: W.NAV_ABOUT };
  let active = $state<SettingsSection>('general');
  let base = $state.raw<Document | null>(null);
  let draft = $state.raw<Document | null>(null);
  let baseRev = $state<number | null>(null);
  let busy = $state(false);
  let serverErrors = $state<FieldError[]>([]);
  let outcome = $state<Outcome | null>(null);
  $effect(() => { active = section; });
  let draftGeneration = -1;
  $effect(() => {
    const generation = store.generation;
    const doc = store.settings.document;
    const rev = store.settings.rev;
    untrack(() => {
      if (draftGeneration !== generation) {
        draftGeneration = generation; base = null; draft = null; baseRev = null; serverErrors = []; outcome = null;
      }
      if (doc && (!draft || (!busy && countChanges(base, draft) === 0))) {
        base = structuredClone($state.snapshot(doc)); draft = structuredClone(base); baseRev = rev;
      }
    });
  });
  const changes = $derived(countChanges(base, draft));
  const changed = $derived(base && draft ? changedPaths(base, draft) : []);
  const errors = $derived(draft ? [...validateSettings(draft), ...serverErrors] : []);
  function edit(doc: Document) { draft = doc; serverErrors = []; outcome = null; }
  function discard() {
    const doc = $state.snapshot(store.settings.document);
    if (doc) { base = structuredClone(doc); draft = structuredClone(doc); baseRev = store.settings.rev; }
    serverErrors = []; outcome = null;
  }
  async function beforeClose() {
    if (busy) return false;
    if (!changes) return true;
    const r = await openDialog({ title: W.DISCARD_TITLE(changes), body: [W.DISCARD_BODY], buttons: [{ id: 'keep', label: W.KEEP_EDITING, isDefault: true }, { id: 'discard', label: W.DISCARD_BUTTON }], cancelId: 'keep' });
    return r.button === 'discard';
  }
  async function setup() { if (await beforeClose()) navigate({ screen: 'setup' }); }
  async function apply(confirmRestart = false) {
    if (!draft || baseRev === null || busy || errors.length) return;
    const submitted = structuredClone(draft);
    busy = true; outcome = null;
    try {
      const r = await call<ApplyResult>('settingsPut', { body: submitted, ifMatch: baseRev, query: confirmRestart ? { confirmRestart: 1 } : undefined });
      // Commit has happened. A failed follow-up GET is not a failed Apply.
      base = submitted; draft = structuredClone(submitted); baseRev = r.body.rev; serverErrors = [];
      for (const t of appliedToasts(r.body.warnings ?? [])) toast(t.text, { tone: t.tone });
      try { await fetchSettings(); } catch { /* Session retries through the shared store. */ }
    } catch (e) {
      const o = e instanceof ApiError ? outcomeFor(e) : { kind: 'engine' as const, message: WE.ENGINE_NOT_ANSWERING };
      if (o.kind === 'confirm') {
        const spec = confirmSpec(o.affected, submitted.channels, (id) => channelName(id, store));
        const r = await openDialog({ title: spec.title, body: spec.body, buttons: [{ id: 'cancel', label: W.CANCEL, isDefault: true }, { id: 'apply', label: spec.button }], cancelId: 'cancel' });
        if (r.button === 'apply') { busy = false; await apply(true); }
      } else { outcome = o; if (o.kind === 'fields') serverErrors = o.errors; }
    } finally { busy = false; }
  }
  async function reload() {
    if (!base || !draft || busy) return;
    busy = true;
    try {
      await fetchSettings(); const fresh = $state.snapshot(store.settings.document);
      if (fresh) { draft = rebaseDraft(fresh, base, draft); base = structuredClone(fresh); baseRev = store.settings.rev; serverErrors = []; outcome = null; }
    } catch (e) { outcome = e instanceof ApiError ? outcomeFor(e) : { kind: 'engine', message: WE.ENGINE_NOT_ANSWERING }; }
    finally { busy = false; }
  }
  async function reapply() {
    if (busy) return; busy = true;
    try { const r = await call<ApplyResult>('settingsReapply'); for (const t of appliedToasts(r.body.warnings ?? [])) toast(t.text, { tone: t.tone }); outcome = null; await fetchSettings(); }
    catch (e) { outcome = e instanceof ApiError ? outcomeFor(e) : { kind: 'engine', message: WE.ENGINE_NOT_ANSWERING }; }
    finally { busy = false; }
  }
</script>
<div class="settings">
  <Page title={W.TITLE} {beforeClose}>
    <div class="settings-layout">
      <nav aria-label={W.TITLE}>
        {#each SETTINGS_SECTIONS as s}<button type="button" class:active={active === s} aria-current={active === s ? 'page' : undefined} onclick={() => { active = s; navigate({ screen: 'settings', section: s }); }}>{labels[s]}</button>{/each}
      <hr /><button type="button" onclick={async () => { if (await beforeClose()) navigate({ screen: 'datasources' }); }}>{D.NAV}</button>
      </nav>
      <div class="settings-content">
        <h2>{labels[active]}</h2>
        {#if draft}
          <fieldset disabled={busy}>
            {#if active === 'general'}<General doc={draft} onedit={edit} />
            {:else if active === 'outputs'}<Outputs doc={draft} {errors} {changed} onedit={edit} onsetup={setup} />
            {:else if active === 'hotkeys'}<Hotkeys doc={draft} {errors} onedit={edit} />
            {:else if active === 'remote'}<Remote doc={draft} {errors} onedit={edit} />
            {:else}<Other section={active} doc={draft} onedit={edit} />{/if}
            {#each errors.filter((e) => e.path !== '' && !['/channels/', '/server/', '/rosstalk/', '/hotkeys/'].some((p) => e.path.startsWith(p))) as error}<p class="error">{error.message}</p>{/each}
          </fieldset>
        {/if}
      </div>
    </div>
  </Page>
  <OutcomeBar {outcome} {changes} running={runningNowLine(store.settings.status?.runningNow)} onreload={reload} ondiscard={discard} onreapply={reapply} onfolder={store.engine.dataDir ? () => void revealPath(store.engine.dataDir!) : undefined} />
  <ApplyBar {changes} errors={errors.length} {busy} onapply={() => void apply()} ondiscard={discard} />
</div>

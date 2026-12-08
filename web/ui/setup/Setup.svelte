<script lang="ts">
  // The Output Setup wizard (UI.md §1, §1.5; r3 p.3–7; r4 p.12–13; ADR 0134): Format →
  // Channels → Outputs → Test over a draft of the settings document. The draft is applied as
  // one PUT with `If-Match` when Next leaves the Outputs step, so the Test step tests the
  // outputs as configured; Finish stops the test pattern and lands on Playout. First launch
  // shows "Skip for now" (one unchanged PUT creates the last-good copy); a re-run shows Cancel.
  import { onMount, untrack } from 'svelte';
  import { type RuntimeNotice, runtimeMissing } from '../health.ts';
  import { ApiError, call } from '../lib/api.ts';
  import { fetchSettings } from '../lib/session.svelte.ts';
  import { channelName, store } from '../lib/store.svelte.ts';
  import type { ApplyResult, FieldError, Settings } from '../lib/types.ts';
  import { openDialog, toast, ui } from '../lib/ui.svelte.ts';
  import { isFieldElement } from '../lib/hotkeys.ts';
  import { openExternal } from '../links.ts';
  import { type Outcome, appliedToasts, confirmSpec, countChanges, outcomeFor, rebaseDraft } from '../settings/draft.ts';
  import { errorAt } from '../settings/validate.ts';
  import { navigate } from '../shell/router.ts';
  import { setup as W } from '../wording/setup.ts';
  import { settings as WS } from '../wording/settings.ts';
  import { FORMATS, familyGroups, formatByLabel, formatLabel, optionText } from './formats.ts';
  import OutputsCard from './OutputsCard.svelte';
  import RuntimeBox from './RuntimeBox.svelte';
  import Stepper from './Stepper.svelte';
  import TestThumbnail from './TestThumbnail.svelte';
  import {
    type Step,
    STEPS,
    addChannel,
    canRemoveChannel,
    documentsDiffer,
    isFirstLaunch,
    joinNames,
    onAirChannelNames,
    removeChannel,
    renameChannel,
    setFillType,
    setNdiEnabled,
    setNdiMode,
    setShowFormat,
    setSourceName,
    showFormat,
    skipToast,
    stepErrors,
    stepIndex,
    testRows,
    wizardRuntimeNotice,
  } from './wizard.ts';

  let step = $state<Step>('format');
  let draft = $state.raw<Settings | null>(null);
  let base = $state.raw<Settings | null>(null);
  let baseRev = $state<number | null>(null);
  let serverErrors = $state<FieldError[]>([]);
  let outcome = $state<Outcome | null>(null);
  let busy = $state(false);
  let pattern = $state(false);
  let patternError = $state<string | null>(null);
  let notice = $state<RuntimeNotice>(null);

  // The draft starts from the store's document once it is loaded (pre-filled on a re-run).
  let draftGeneration = -1;
  $effect(() => {
    const generation = store.generation;
    const doc = store.settings.document;
    const rev = store.settings.rev;
    untrack(() => {
      if (draftGeneration !== generation) {
        draftGeneration = generation; draft = null; base = null; baseRev = null;
        serverErrors = []; outcome = null; step = 'format'; started.clear(); pattern = false;
      }
      if (doc && !draft) {
        draft = structuredClone($state.snapshot(doc));
        base = structuredClone($state.snapshot(doc));
        baseRev = rev;
      }
    });
  });

  $effect(() => {
    const next = wizardRuntimeNotice(untrack(() => notice), store.health);
    untrack(() => {
      if (next !== notice) notice = next;
    });
  });

  const firstLaunch = $derived(isFirstLaunch(store.settings.status));
  const missing = $derived(runtimeMissing(store.health));
  const errors = $derived(draft ? [...stepErrors(draft, step), ...serverErrors] : []);
  const nextEnabled = $derived(draft !== null && errors.length === 0 && !busy);
  const dirty = $derived(draft !== null && base !== null && documentsDiffer(draft, base));
  const channelNames = $derived(draft?.channels.map((c) => c.name.trim() || c.id) ?? []);
  const onAir = $derived(onAirChannelNames(store.playout, (id) => channelName(id, store)));
  const healthFor = (id: string) => store.health?.channels?.find((c) => c.id === id) ?? null;

  function edit(next: Settings) {
    draft = next;
    serverErrors = [];
    outcome = null;
  }

  async function checkAgain() {
    for (const ch of draft?.channels ?? []) {
      await call('outputsNdiCheck', { body: { channel: ch.id } });
    }
  }

  /** PUT the draft; returns true when it applied (or nothing differed). */
  async function apply(doc: Settings, confirmRestart = false): Promise<boolean> {
    if (baseRev === null) return false;
    busy = true;
    outcome = null;
    try {
      const r = await call<ApplyResult>('settingsPut', {
        body: doc,
        ifMatch: baseRev,
        query: confirmRestart ? { confirmRestart: 1 } : undefined,
      });
      base = structuredClone($state.snapshot(doc));
      draft = structuredClone($state.snapshot(doc));
      baseRev = r.body.rev;
      for (const t of appliedToasts(r.body.warnings ?? [])) toast(t.text, { tone: t.tone });
      try { await fetchSettings(); } catch { /* A committed Apply is still committed. */ }
      return true;
    } catch (e) {
      if (!(e instanceof ApiError)) throw e;
      const o = outcomeFor(e);
      switch (o.kind) {
        case 'fields':
          serverErrors = o.errors;
          return false;
        case 'confirm': {
          // UI.md §4 restart confirm (a format/mode change on an on-air channel). D-054: a
          // removal never asks; the engine no longer answers 428 for it.
          const spec = confirmSpec(o.affected, doc.channels, (id) => channelName(id, store));
          const r = await openDialog({
            title: spec.title,
            body: spec.body,
            buttons: [
              { id: 'cancel', label: WS.CANCEL, isDefault: true },
              { id: 'apply', label: spec.button },
            ],
            cancelId: 'cancel',
          });
          if (r.button !== 'apply') return false;
          busy = false;
          return apply(doc, true);
        }
        default:
          outcome = o;
          return false;
      }
    } finally {
      busy = false;
    }
  }

  async function reloadAndKeep() {
    if (!draft || !base) return;
    await fetchSettings();
    const fresh = $state.snapshot(store.settings.document);
    if (!fresh) return;
    draft = rebaseDraft(fresh, base, draft);
    base = structuredClone(fresh);
    baseRev = store.settings.rev;
    outcome = null;
  }

  function discardMine() {
    if (!store.settings.document) return;
    draft = structuredClone($state.snapshot(store.settings.document));
    base = structuredClone($state.snapshot(store.settings.document));
    baseRev = store.settings.rev;
    outcome = null;
  }

  async function next() {
    if (!draft || !nextEnabled) return;
    if (step === 'outputs') {
      // First launch applies even an unchanged document once (UI.md §2.11: last-good exists).
      if (dirty || firstLaunch) {
        if (!(await apply(draft))) return;
      }
      step = 'test';
      return;
    }
    const i = stepIndex(step);
    step = STEPS[i + 1] ?? step;
  }

  async function back() {
    if (step === 'test') await stopPattern();
    const i = stepIndex(step);
    step = STEPS[i - 1] ?? step;
  }

  // Remember each successful start independently: a later channel can fail. Stop attempts
  // every started channel, even when one stop fails; never leave a partial start untracked.
  const started = new Set<string>();
  let patternFlight: Promise<void> | null = null;
  let disposed = false;
  function setPattern(on: boolean): Promise<void> {
    if (patternFlight) return patternFlight;
    if (busy) return Promise.resolve();
    const work = runPattern(on);
    patternFlight = work;
    void work.finally(() => { patternFlight = null; });
    return work;
  }
  async function runPattern(on: boolean) {
    busy = true;
    patternError = null;
    const ids = on ? (draft?.channels ?? []).map((c) => c.id) : [...started];
    for (const channel of ids) {
      if (on && disposed) break;
      try {
        await call('outputsTestPattern', { body: { on, channel } });
        if (on) started.add(channel);
        else started.delete(channel);
      } catch (e) {
        patternError = e instanceof ApiError ? e.title : W.TEST_PATTERN_FAILED;
      }
    }
    pattern = started.size > 0;
    busy = false;
  }

  async function stopPattern() {
    await patternFlight;
    if (started.size) await setPattern(false);
  }

  async function finish() {
    await stopPattern();
    navigate({ screen: 'playout' });
  }

  async function skip() {
    if (!draft || !base) return;
    if (await apply(base)) {
      toast(skipToast(base, missing !== null));
      navigate({ screen: 'playout' });
    }
  }

  async function cancel() {
    if (dirty) {
      const r = await openDialog({
        title: W.CANCEL_TITLE,
        body: [W.CANCEL_BODY],
        buttons: [
          { id: 'keep', label: W.KEEP_EDITING, isDefault: true },
          { id: 'discard', label: W.DISCARD },
        ],
        cancelId: 'keep',
      });
      if (r.button !== 'discard') return;
    }
    await stopPattern();
    navigate({ screen: 'playout' });
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.defaultPrevented || ui.dialogs.length || isFieldElement(e.target instanceof Element ? e.target : null)) return;
    if (e.key === 'Escape' && !firstLaunch) {
      e.preventDefault();
      void cancel();
    }
  }

  function openExternalTools() {
    void openExternal(W.NDI_TOOLS_URL);
  }

  onMount(() => () => {
    disposed = true;
    void stopPattern();
  });
</script>

<svelte:window onkeydown={onKeydown} />

<section class="setup" data-testid="setup">
  <header class="head">
    <h1>{W.TITLE}</h1>
    <span class="sub">{firstLaunch ? W.FIRST_LAUNCH : W.STEP_OF(stepIndex(step) + 1, STEPS.length)}</span>
  </header>

  {#if draft}
    <div class="stepper-row"><Stepper {step} doc={draft} /></div>

    <div class="content">
      {#if step === 'format'}
        <h2>{W.FORMAT_QUESTION}</h2>
        <p class="help">{W.FORMAT_HELP}</p>
        <select
          class="format"
          aria-label={W.STEP_FORMAT}
          value={formatLabel(showFormat(draft))}
          onchange={(e) => {
            const f = formatByLabel(e.currentTarget.value);
            if (f && draft) edit(setShowFormat(draft, f));
          }}
        >
          {#each familyGroups() as g (g.family)}
            <optgroup label={g.label}>
              {#each g.rows as row (row.label)}
                <option value={row.label}>{optionText(row)}</option>
              {/each}
            </optgroup>
          {/each}
        </select>
        <p class="hint">{W.FORMAT_INTERLACED}</p>
      {:else if step === 'channels'}
        <h2>{W.CHANNELS_TITLE}</h2>
        <p class="help">{W.CHANNELS_HELP}</p>
        <div class="channels" data-testid="channels">
          {#each draft.channels as ch, i (ch.id)}
            {@const err = errorAt(errors, `/channels/${i}/name`)}
            <div class="channel-row">
              <span class="num">{i + 1}</span>
              <div class="name-cell">
                <input
                  type="text"
                  aria-label={W.CHANNEL_NAME_LABEL}
                  class:invalid={!!err}
                  aria-invalid={!!err}
                  value={ch.name}
                  placeholder={i > 0 ? W.CHANNEL_PLACEHOLDER : ''}
                  oninput={(e) => draft && edit(renameChannel(draft, ch.id, e.currentTarget.value))}
                />
                {#if err}<p class="error">{err}</p>{/if}
              </div>
              <span class="fmt">{formatLabel(ch.format)}</span>
              {#if canRemoveChannel(draft, ch.id)}
                <button type="button" onclick={() => draft && edit(removeChannel(draft, ch.id))}>✕ {W.CHANNEL_REMOVE}</button>
              {:else}
                <span></span>
              {/if}
            </div>
          {/each}
        </div>
        <div class="add-row">
          <button type="button" disabled={draft.channels.length >= 4} onclick={() => draft && edit(addChannel(draft))}>{W.ADD_CHANNEL}</button>
          <span class="hint">{W.UP_TO_FOUR}</span>
        </div>
      {:else if step === 'outputs'}
        <h2>{W.OUTPUTS_QUESTION}</h2>
        <p class="help">{W.OUTPUTS_HELP}</p>
        {#if onAir.length}
          <p class="on-air-note">ⓘ {W.ON_AIR_NOTE(joinNames(onAir))}</p>
        {/if}
        <RuntimeBox {notice} {missing} foundText={W.RUNTIME_FOUND_WIZARD(joinNames(channelNames))} {checkAgain} />
        <div class="cards">
          {#each draft.channels as ch, i (ch.id)}
            <OutputsCard
              channel={ch}
              index={i}
              first={i === 0}
              {errors}
              runtimeMissing={missing !== null}
              onpatch={(patch) => {
                if (!draft) return;
                let d = draft;
                if (patch.enabled !== undefined) d = setNdiEnabled(d, ch.id, patch.enabled);
                if (patch.sourceName !== undefined) d = setSourceName(d, ch.id, patch.sourceName);
                if (patch.mode !== undefined) d = setNdiMode(d, ch.id, patch.mode);
                if (patch.fillType !== undefined) d = setFillType(d, ch.id, patch.fillType);
                edit(d);
              }}
            />
          {/each}
        </div>
        {#if outcome && outcome.kind !== 'applied'}
          <div class="outcome {outcome.kind === 'stale' ? 'warn' : 'error'}" role="alert" data-testid="setup-outcome">
            <span class="light {outcome.kind === 'stale' ? 'warn' : 'error'}">{outcome.kind === 'stale' ? '' : '!'}</span>
            <p>{outcome.message}</p>
            {#if outcome.kind === 'stale'}
              <button type="button" onclick={reloadAndKeep}>{WS.OUTCOME_RELOAD_KEEP(countChanges(base, draft))}</button>
              <button type="button" onclick={discardMine}>{WS.OUTCOME_DISCARD_MINE}</button>
            {/if}
          </div>
        {/if}
      {:else}
        {#if missing}
          <h2>{W.TEST_NOTHING_TITLE}</h2>
          <p class="help">{W.TEST_NOTHING_HELP}</p>
          <RuntimeBox {notice} {missing} foundText={W.RUNTIME_FOUND_WIZARD(joinNames(channelNames))} {checkAgain} />
        {/if}
        <div class="pattern-row">
          <button type="button" class:on={pattern} onclick={() => setPattern(!pattern)} data-testid="test-pattern">
            {pattern ? W.STOP_TEST_PATTERN : W.SEND_TEST_PATTERN}
          </button>
          <span class="hint">{pattern ? W.TEST_RUNS_EVERYWHERE : W.TEST_HELP}</span>
        </div>
        {#if patternError}<p class="error">{patternError}</p>{/if}
        <div class="cards thumbs">
          {#each draft.channels as ch (ch.id)}
            {@const health = healthFor(ch.id)}
            <div class="thumb-card">
              <h3>{ch.name}</h3>
              <TestThumbnail channelId={ch.id} channelName={ch.name} />
              {#each testRows(health) as row (row.name)}
                <div class="test-row {row.tone}">
                  <span class="light {row.tone}">{row.tone === 'error' ? '!' : ''}</span>
                  <span class="kind">{W.TEST_ROW_KIND}</span>
                  <span class="src">{row.name}</span>
                  <span class="status">{row.status}</span>
                </div>
                {#if row.whatToDo}
                  <p class="what-to-do">
                    {#if row.tone === 'warn'}
                      {row.whatToDo.replace(/\s*\(ndi\.video\/tools ↗\)\.$/, '')}
                      (<button type="button" class="link ndi-link" onclick={() => openExternalTools()}>{W.NDI_TOOLS_LINK}</button>).
                    {:else}
                      {row.whatToDo}
                    {/if}
                  </p>
                {/if}
              {/each}
            </div>
          {/each}
        </div>
      {/if}
    </div>
  {/if}

  <footer class="foot">
    {#if step === 'test' && missing}
      <span class="hint">{W.TEST_FOOTER_NO_RUNTIME}</span>
    {:else if firstLaunch}
      <button type="button" onclick={skip} disabled={busy} data-testid="skip">{W.SKIP}</button>
      <span class="hint">{W.SKIP_NOTE}</span>
    {:else}
      <button type="button" onclick={cancel} data-testid="cancel">{W.CANCEL}</button>
    {/if}
    <span class="spacer"></span>
    {#if step !== 'format'}
      <button type="button" onclick={back} disabled={busy}>{W.BACK}</button>
    {/if}
    {#if step === 'test'}
      <button type="button" class="primary" onclick={finish} data-testid="finish">{W.FINISH}</button>
    {:else}
      <button type="button" class="primary" onclick={next} disabled={!nextEnabled} data-testid="next">{W.NEXT}</button>
    {/if}
  </footer>
</section>

<style>
  .setup {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }
  .head {
    display: flex;
    align-items: baseline;
    gap: var(--space-5);
    padding: var(--space-4) var(--space-6) 0;
  }
  h1 {
    margin: 0;
    font-size: var(--size-screen-title);
    font-weight: 700;
  }
  .sub {
    color: var(--text-2);
  }
  .stepper-row {
    padding: var(--space-5) 120px;
  }
  .content {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 0 120px var(--space-6);
  }
  h2 {
    margin: var(--space-3) 0 var(--space-1);
    font-size: var(--size-wizard-question);
    font-weight: 700;
  }
  h3 {
    margin: 0 0 var(--space-2);
    font-size: var(--size-body);
    font-weight: 700;
  }
  .help {
    margin: 0 0 var(--space-5);
    color: var(--text-2);
  }
  .hint {
    color: var(--text-3);
    font-size: var(--size-small);
  }
  .on-air-note {
    margin: 0 0 var(--space-4);
    padding: var(--space-3) var(--space-4);
    border-radius: var(--radius-control);
    background: var(--surface-1);
    color: var(--text-2);
  }
  select.format {
    width: 340px;
    height: var(--control-height-dialog);
  }
  .format + .hint {
    margin-top: var(--space-2);
  }
  .channels {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    width: 680px;
    padding: var(--space-4);
    background: var(--surface-1);
    border: 1px solid var(--border);
    border-radius: var(--radius-panel);
  }
  .channel-row {
    display: grid;
    grid-template-columns: 24px 1fr 110px 110px;
    align-items: start;
    gap: var(--space-4);
  }
  .num {
    color: var(--text-3);
    padding-top: 9px;
  }
  .name-cell input {
    width: 100%;
  }
  input.invalid {
    border-color: var(--error);
  }
  .fmt {
    color: var(--text-3);
    font-size: var(--size-small);
    padding-top: 10px;
  }
  .add-row {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    margin-top: var(--space-4);
  }
  .error {
    margin: var(--space-1) 0 0;
    color: var(--error);
    font-size: var(--size-small);
  }
  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(420px, 1fr));
    gap: var(--space-6);
  }
  .outcome {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    margin-top: var(--space-5);
    padding: var(--space-3) var(--space-4);
    border-radius: var(--radius-panel);
  }
  .outcome.error {
    border: 1px solid var(--error);
    background: var(--error-tint);
  }
  .outcome.warn {
    border: 1px solid var(--warn);
    background: var(--warn-tint);
  }
  .outcome p {
    flex: 1;
    margin: 0;
  }
  .pattern-row {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    margin-bottom: var(--space-5);
  }
  .pattern-row button {
    height: var(--control-height-dialog);
    padding: 0 var(--space-4);
    font-size: var(--size-body);
    font-weight: 600;
  }
  .thumb-card {
    min-width: 0;
  }
  .test-row {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    margin-top: var(--space-3);
  }
  .test-row .kind {
    color: var(--text-2);
  }
  .test-row .src {
    font-family: var(--font-mono);
    font-size: 14px;
  }
  .test-row.warn .status {
    color: var(--warn);
  }
  .test-row.error .status {
    color: var(--error);
  }
  .test-row.off .status {
    color: var(--off);
  }
  .what-to-do {
    margin: var(--space-1) 0 0 26px;
    color: var(--text-2);
    font-size: var(--size-small);
  }
  .foot {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-4) var(--space-6);
    background: var(--surface-1);
    border-top: 1px solid var(--border);
  }
  .foot button {
    height: var(--control-height-dialog);
    padding: 0 var(--space-5);
    font-size: var(--size-body);
    font-weight: 600;
  }
  .spacer {
    flex: 1;
  }
</style>

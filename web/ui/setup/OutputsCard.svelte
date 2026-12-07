<script lang="ts">
  // One channel's NDI card (UI.md §1.3 rev 4: the NDI block only; r4 p.12; Settings → Outputs
  // reuses it, r3 p.15). The card edits a channel through `onpatch`; errors arrive by JSON
  // pointer; the source name follows the channel's name until edited (D-001); the fill type
  // defaults by mode (D-010 / D-045) and the Separate mode shows the two exact source names.
  import type { Snippet } from 'svelte';
  import { NDI_SITE } from '../health.ts';
  import type { Channel, FieldError, Ndi } from '../lib/types.ts';
  import { openExternal } from '../links.ts';
  import Disclosure from '../settings/Disclosure.svelte';
  import { effectiveFillType, effectiveSourceName, errorAt, separateNames } from '../settings/validate.ts';
  import { settings as WS } from '../wording/settings.ts';
  import { setup as W } from '../wording/setup.ts';

  export interface NdiPatch {
    enabled?: boolean;
    sourceName?: string;
    mode?: Ndi['mode'];
    fillType?: NonNullable<Ndi['fillType']>;
  }

  interface Props {
    channel: Channel;
    /** Index in the document (the errors' `/channels/{i}` prefix). */
    index: number;
    /** "NDI®" on the first mention per screen (UI.md §0.5). */
    first?: boolean;
    errors?: readonly FieldError[];
    runtimeMissing?: boolean;
    /** Pointers changed against the saved document (Settings shows a "changed" tag). */
    changed?: readonly string[];
    onpatch: (patch: NdiPatch) => void;
    /** Settings: the live status light and the Rename / Remove buttons. */
    header?: Snippet;
    /** Settings: the per-channel format and layer count inside Advanced. */
    extra?: Snippet;
    /** Shown under the card title (the wizard's "Turn on at least one output"). */
    footer?: Snippet;
  }
  let { channel, index, first = false, errors = [], runtimeMissing = false, changed = [], onpatch, header, extra, footer }: Props = $props();

  const p = $derived(`/channels/${index}`);
  const nameError = $derived(errorAt(errors, `${p}/ndi/sourceName`));
  const enabledError = $derived(errorAt(errors, `${p}/ndi/enabled`));
  const sourceName = $derived(effectiveSourceName(channel));
  const fill = $derived(effectiveFillType(channel.ndi));
  const separate = $derived(channel.ndi.mode === 'separate');
  const names = $derived(separateNames(channel));
  const isChanged = (leaf: string) => changed.includes(`${p}/ndi/${leaf}`);
  const fillLabel = (t: NonNullable<Ndi['fillType']>) => (t === 'shaped' ? W.FILL_SHAPED : W.FILL_UNSHAPED);
</script>

<article class="card" data-testid="outputs-card-{channel.id}">
  <div class="title-row">
    <h3>{channel.name.trim() || W.CHANNEL_NEW_NAME(Number(channel.id))}</h3>
    {#if header}{@render header()}{/if}
  </div>

  <label class="check">
    <input type="checkbox" checked={channel.ndi.enabled} onchange={(e) => onpatch({ enabled: e.currentTarget.checked })} />
    <span class="check-label">{first ? W.NDI_OUTPUT_FIRST : W.NDI_OUTPUT}</span>
    {#if isChanged('enabled')}<span class="chip changed">{WS.CHANGED_TAG}</span>{/if}
    <span class="spacer"></span>
    <button type="button" class="link ndi-link" onclick={() => openExternal(NDI_SITE)}>{W.NDI_LINK}</button>
  </label>
  {#if enabledError}<p class="error" data-testid="enabled-error">{enabledError}</p>{/if}

  {#if channel.ndi.enabled}
    {#if runtimeMissing}
      <p class="waits" data-testid="waits-for-runtime">{W.WAITS_FOR_RUNTIME}</p>
    {/if}
    <div class="grid">
      <label class="field-label" for="source-{channel.id}">{W.SOURCE_NAME}</label>
      <div>
        <input
          id="source-{channel.id}"
          type="text"
          class="mono"
          class:invalid={!!nameError}
          value={channel.ndi.sourceName ?? sourceName}
          placeholder={sourceName}
          aria-invalid={!!nameError}
          oninput={(e) => onpatch({ sourceName: e.currentTarget.value })}
        />
        {#if isChanged('sourceName')}<span class="chip changed">{WS.CHANGED_TAG}</span>{/if}
        {#if nameError}<p class="error" data-testid="source-name-error">{nameError}</p>{/if}
      </div>

      <span class="field-label">{W.KEY_AND_FILL}</span>
      <div class="radios">
        <label class="radio">
          <input type="radio" name="mode-{channel.id}" checked={!separate} onchange={() => onpatch({ mode: 'fillAlpha' })} />
          <span>{W.MODE_FILL_ALPHA} <span class="hint">{W.MODE_FILL_ALPHA_HINT}</span></span>
        </label>
        <label class="radio">
          <input type="radio" name="mode-{channel.id}" checked={separate} onchange={() => onpatch({ mode: 'separate' })} />
          <span>{W.MODE_SEPARATE}</span>
          {#if isChanged('mode')}<span class="chip changed">{WS.CHANGED_TAG}</span>{/if}
        </label>
        {#if separate}
          <p class="names mono" data-testid="separate-names">{names[0]} · {names[1]}</p>
        {/if}
      </div>

      {#if separate}
        <span class="field-label">{W.FILL_TYPE_SEPARATE}</span>
        <div class="radios">
          <label class="radio">
            <input type="radio" name="fill-{channel.id}" checked={fill === 'shaped'} onchange={() => onpatch({ fillType: 'shaped' })} />
            <span>{W.FILL_SHAPED} <span class="hint">· {W.FILL_DEFAULT_SEPARATE}</span></span>
          </label>
          <label class="radio">
            <input type="radio" name="fill-{channel.id}" checked={fill === 'unshaped'} onchange={() => onpatch({ fillType: 'unshaped' })} />
            <span>{W.FILL_UNSHAPED}</span>
          </label>
          <p class="hint note">ⓘ {W.FILL_CONFIRM_SWITCHER}</p>
        </div>
      {/if}
    </div>

    <div class="advanced">
      <Disclosure label={W.ADVANCED} summary={separate ? null : W.ADVANCED_FILL_SUMMARY(fillLabel(fill))}>
        {#if !separate}
          <div class="grid">
            <span class="field-label">{W.FILL_TYPE}</span>
            <div class="radios">
              <label class="radio">
                <input type="radio" name="fill-{channel.id}" checked={fill === 'unshaped'} onchange={() => onpatch({ fillType: 'unshaped' })} />
                <span>{W.FILL_UNSHAPED} <span class="hint">· {W.FILL_DEFAULT_FILL_ALPHA}</span></span>
              </label>
              <label class="radio">
                <input type="radio" name="fill-{channel.id}" checked={fill === 'shaped'} onchange={() => onpatch({ fillType: 'shaped' })} />
                <span>{W.FILL_SHAPED}</span>
              </label>
              <p class="hint note">ⓘ {W.FILL_SHAPED_HINT}</p>
            </div>
          </div>
        {/if}
        {#if extra}{@render extra()}{/if}
      </Disclosure>
    </div>
  {/if}
  {#if !channel.ndi.enabled && extra}
    <div class="advanced"><Disclosure label={W.ADVANCED}>{@render extra()}</Disclosure></div>
  {/if}
  {#if footer}{@render footer()}{/if}
</article>

<style>
  .card {
    background: var(--surface-1);
    border: 1px solid var(--border);
    border-radius: var(--radius-panel);
    padding: var(--space-5) var(--space-6);
  }
  .title-row {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    margin-bottom: var(--space-3);
  }
  h3 {
    margin: 0;
    flex: 1;
    font-size: var(--size-panel-title);
    font-weight: 700;
  }
  .check {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    font-weight: 600;
  }
  .check input {
    width: 18px;
    height: 18px;
    accent-color: var(--focus);
  }
  .spacer {
    flex: 1;
  }
  .waits {
    margin: var(--space-1) 0 0 26px;
    color: var(--warn);
    font-size: var(--size-small);
  }
  .grid {
    display: grid;
    grid-template-columns: 120px 1fr;
    gap: var(--space-3) var(--space-4);
    align-items: start;
    margin: var(--space-4) 0 0 26px;
  }
  .field-label {
    color: var(--text-2);
    padding-top: 8px;
  }
  input[type='text'] {
    width: 100%;
  }
  input.invalid {
    border-color: var(--error);
  }
  .radios {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding-top: 6px;
  }
  .radio {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  .radio input {
    width: 16px;
    height: 16px;
    margin: 0;
    accent-color: var(--focus);
  }
  .hint {
    color: var(--text-3);
  }
  .note {
    margin: 0;
    font-size: var(--size-small);
  }
  .names {
    margin: 0 0 0 24px;
    color: var(--text-2);
    font-size: 14px;
  }
  .error {
    margin: var(--space-1) 0 0;
    color: var(--error);
    font-size: var(--size-small);
  }
  .error::before {
    content: '● ! ';
    font-size: 10px;
  }
  .advanced {
    margin: var(--space-4) 0 0 26px;
  }
  .chip.changed {
    height: 18px;
    background: var(--surface-3);
    color: var(--text-2);
    text-transform: none;
    letter-spacing: 0;
    font-weight: 500;
    font-size: var(--size-label);
  }
</style>

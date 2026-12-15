<script lang="ts">
  import type { Document } from '../../shared/designed';
  import type { DocumentChange } from '../../shared/editor-ui';
  import { editorFlag, ancestors, paintOrder } from './canvas/geometry';
  import { reparent, setEditorFlag } from './model/draft';
  import { editWords as W, wordingNeeded as N } from '../wording/edit-canvas';
  interface Props { document: Document; selectedIds: string[]; onSelect(ids: string[]): void; onDocumentChange(next: Document, change: DocumentChange): void; onError(error: string): void }
  let { document: doc, selectedIds, onSelect, onDocumentChange, onError }: Props = $props();
  let dragging = $state<string | undefined>(), collapsed = $state<string[]>([]);
  function run(fn: () => Document) { try { onDocumentChange(fn(), { transactionId: crypto.randomUUID() }); } catch { onError(N.invalidValue); } }
  function move(id: string, offset: number) {
    const e = doc.elements.find(e => e.id === id); if (!e) return;
    const siblings = doc.elements.filter(n => n.parentId === e.parentId), at = siblings.findIndex(n => n.id === id), target = offset < 0 ? siblings[at-1]?.id : siblings[at+2]?.id;
    run(() => reparent(doc, id, e.parentId, target));
  }
</script>
<section class="elements" data-testid="elements">
  <h2>{W.ELEMENTS}</h2>
  <div class="tree" role="tree" aria-label={W.ELEMENTS}>
    {#each paintOrder(doc).filter(e => !ancestors(doc,e.id).slice(0,-1).some(a => collapsed.includes(a.id))) as e (e.id)}
      {@const depth = ancestors(doc,e.id).length-1}
      {@const locked = editorFlag(doc,e.id,'locked')}
      <div class="row" role="treeitem" tabindex="-1" aria-selected={selectedIds.includes(e.id)} aria-level={depth+1} draggable={!locked} ondragstart={ev => { dragging = e.id; ev.dataTransfer?.setData('text/plain',e.id); }} ondragend={() => dragging = undefined} ondragover={ev => ev.preventDefault()} ondrop={ev => { ev.preventDefault(); ev.stopPropagation(); if (dragging) run(() => reparent(doc, dragging!, e.kind === 'group' && !ev.shiftKey ? e.id : e.parentId, e.kind === 'group' && !ev.shiftKey ? undefined : e.id)); dragging = undefined; }} style:padding-left="{depth*12}px">
        {#if e.kind === 'group'}<button class="small" data-testid="expand-{e.id}" aria-label={e.name} aria-expanded={!collapsed.includes(e.id)} onclick={() => collapsed = collapsed.includes(e.id) ? collapsed.filter(id => id !== e.id) : [...collapsed,e.id]}>{collapsed.includes(e.id) ? '▸' : '▾'}</button>{/if}
        <button class="name" class:inactive={locked||editorFlag(doc,e.id,'hidden')} data-testid="element-{e.id}" onclick={() => onSelect([e.id])}>{e.name}{Object.keys(e.bindings).length ? ' 🔗' : ''}</button>
        <button class="small" data-testid="eye-{e.id}" title={doc.editor?.elements[e.id]?.hidden?N.show:N.hide} aria-label="{N.show} {e.name}" aria-pressed={!doc.editor?.elements[e.id]?.hidden} onclick={() => run(() => setEditorFlag(doc,e.id,'hidden',!doc.editor?.elements[e.id]?.hidden))}><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12Z" /><circle cx="12" cy="12" r="3" />{#if doc.editor?.elements[e.id]?.hidden}<path d="m3 3 18 18" />{/if}</svg></button>
        <button class="small" data-testid="lock-{e.id}" title={N.lock} aria-label="{N.lock} {e.name}" aria-pressed={doc.editor?.elements[e.id]?.locked ?? false} onclick={() => run(() => setEditorFlag(doc,e.id,'locked',!doc.editor?.elements[e.id]?.locked))}><svg viewBox="0 0 24 24" aria-hidden="true"><rect x="5" y="10" width="14" height="11" rx="2" /><path d={locked?'M8 10V6a4 4 0 0 1 8 0v4':'M8 10V6a4 4 0 0 1 8 0'} /><path d="M12 14v3" /></svg></button>
      </div>
      {#if selectedIds.includes(e.id)}
        <div class="reorder"><button data-testid="reorder-up-{e.id}" disabled={locked || doc.elements.filter(n => n.parentId === e.parentId)[0]?.id === e.id} onclick={() => move(e.id,-1)}>{N.moveUp}</button><button data-testid="reorder-down-{e.id}" disabled={locked || doc.elements.filter(n => n.parentId === e.parentId).at(-1)?.id === e.id} onclick={() => move(e.id,1)}>{N.moveDown}</button>
          <label>{N.parent}<select data-testid="parent-{e.id}" disabled={locked} value={e.parentId ?? ''} onchange={ev => run(() => reparent(doc,e.id,ev.currentTarget.value || undefined))}><option value="">{N.root}</option>{#each doc.elements.filter(n => n.kind === 'group' && !ancestors(doc,n.id).some(a => a.id === e.id)) as group}<option value={group.id}>{group.name}</option>{/each}</select></label>
        </div>
      {/if}
    {/each}
  </div>
</section>
<style>
  .elements { padding: 16px 8px; border-top: 1px solid var(--border); } h2 { font-size: var(--size-label); letter-spacing: var(--tracking-label); padding: 0 8px; margin: 0 0 12px; }
  .row { display: flex; align-items: center; min-height: 32px; } .row[aria-selected='true'] { outline: 2px solid var(--focus); outline-offset: -2px; background: var(--surface-3); }
  button { background: transparent; border: 0; padding: 0 4px; } .name { flex: 1; min-width: 0; text-align: left; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; } .name.inactive {opacity:.75;} .small {width:28px;min-height:28px;flex:none;display:inline-flex;align-items:center;justify-content:center;padding:0;} svg {width:18px;height:18px;fill:none;stroke:currentColor;stroke-width:1.5;}
  .reorder { display: flex; flex-wrap: wrap; gap: 4px; padding: 8px; } .reorder button { max-width: 48%; font-size: var(--size-small); overflow: hidden; } label { width: 100%; color: var(--text-2); font-size: var(--size-small); } select { max-width: 100%; width: 100%; }
</style>

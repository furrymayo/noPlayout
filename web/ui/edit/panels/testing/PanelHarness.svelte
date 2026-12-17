<script lang="ts">
  import { untrack, type Component } from 'svelte';
  import type { DraftPanelProps } from '../../../../shared/editor-ui';
  let { panel: Panel, initial, changed = (_next: unknown) => {} }: { panel: Component<DraftPanelProps>; initial: DraftPanelProps; changed?(next: unknown): void } = $props();
  let draft = $state(untrack(() => initial.draft)), selection = $state(untrack(() => initial.selection)), data = $state(untrack(() => initial.data));
</script>
<Panel {...initial} {draft} {selection} {data}
  onDocumentChange={(next, change) => { changed({ next, change }); draft = { ...draft, document: next, dirty: true, editSequence: draft.editSequence + 1 }; }}
  onSelectionChange={next => selection = next} onPreviewData={next => data = next} />

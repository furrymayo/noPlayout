<script lang="ts">
  import type {FontRecord} from '../../../shared/designed';
  import type {EditorService} from '../../../shared/editor-ui';
  import {panels as W} from '../../wording/edit-panels';
  import FontImportDialog from '../FontImportDialog.svelte';
  let {service,onImported}:{service:EditorService;onImported(font:FontRecord):void}=$props();
  let open=$state(false);
</script>
<button data-testid="u2-font-import" onclick={()=>open=true}>{W.importFont}</button>
{#if open}<FontImportDialog {service} onImported={font=>{open=false;onImported(font);}} onClose={()=>open=false} />{/if}

<script lang="ts">
  import type {TransferCompositionProps} from '../composition';
  let {exportContext,native,onSaveFirst}: TransferCompositionProps = $props();
</script>
<output data-testid="transfer-context">{JSON.stringify(exportContext)}</output>
<output data-testid="transfer-native">{native === undefined ? 'absent' : 'present'}</output>
<button data-testid="transfer-save-first" disabled={!onSaveFirst} onclick={()=>onSaveFirst?.()}>test save</button>

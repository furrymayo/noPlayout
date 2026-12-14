<script lang="ts">
  import Modal from '../transfer/Modal.svelte';
  import { linkLine,type BrokenUse } from './links';
  let {breaks,onCancel,onSaveAnyway}:{breaks:BrokenUse[];onCancel():void;onSaveAnyway():void}=$props();
</script>
<Modal title={`Save and stop ${breaks.length} ${breaks.length===1?'link':'links'}?`} testId="u2-link-save-dialog" onClose={onCancel}>
  <p>These rundown items link fields you changed. After Save they stop following their variables:</p>
  <ul>{#each breaks.slice(0,6) as use,i(i)}<li>{linkLine(use)}: {use.reason}</li>{/each}</ul>
  {#if breaks.length>6}<details data-testid="u2-link-save-more"><summary>+{breaks.length-6} more</summary><ul>{#each breaks.slice(6) as use,i(i)}<li>{linkLine(use)}: {use.reason}</li>{/each}</ul></details>{/if}
  <p>On air, they keep their last value. From the next TAKE they show their typed value. The links stay in the show: change the fields back and save, and they work again; or re-link them in Playout.</p>
  <p class="scope">Only this show is checked. Other shows that use this graphic may have links too.</p>
  <div class="buttons"><button data-dialog-cancel data-testid="u2-link-save-cancel" onclick={onCancel}>Cancel</button><button data-testid="u2-link-save-anyway" onclick={onSaveAnyway}>Save anyway</button></div>
</Modal>
<style>
  .scope { color:var(--text-3);font-size:var(--size-small); } .buttons { display:flex;justify-content:flex-end;gap:var(--space-2);margin-top:var(--space-4); }
  button { height:var(--control-height-dialog); } li { overflow-wrap:anywhere; }
</style>

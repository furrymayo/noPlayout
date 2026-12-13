<script lang="ts">
  import {onMount} from 'svelte';
  import type {FieldsCompositionProps} from '../composition';
  import type {LinkImpactService} from '../model/link-impact';
  let {draft,registerSaveGuard,linkService}:FieldsCompositionProps & {linkService?:LinkImpactService}=$props();
  onMount(()=>{
    const abort=new AbortController();
    const unregister=registerSaveGuard?.(async()=>{const result=await linkService?.inspect(structuredClone(draft.document),abort.signal);return !abort.signal.aborted&&result?.ok===true&&result.value.breaks.length===0;});
    return()=>{abort.abort();unregister?.();};
  });
</script>
<output data-testid="link-probe">{linkService?'supplied':'absent'}</output>

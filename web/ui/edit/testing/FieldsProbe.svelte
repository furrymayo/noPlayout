<script lang="ts">
  import {getContext,onMount} from 'svelte';
  import {SAVE_GUARD_CONTEXT,type FieldsCompositionProps,type RegisterSaveGuard} from '../composition';
  let {registerSaveGuard}: FieldsCompositionProps = $props();
  const fromContext=getContext<RegisterSaveGuard>(SAVE_GUARD_CONTEXT);
  onMount(()=>registerSaveGuard?.(async()=>false));
</script>
<output data-testid="guard-probe">{typeof registerSaveGuard === 'function' && fromContext === registerSaveGuard ? 'registered' : 'missing'}</output>

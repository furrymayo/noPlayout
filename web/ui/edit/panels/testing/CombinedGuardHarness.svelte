<script lang="ts">
  import {untrack} from 'svelte';
  import type {Document} from '../../../../shared/designed';
  import type {DraftContext,EditorSelection,EditorService} from '../../../../shared/editor-ui';
  import type {RegisterSaveGuard} from '../../fields/links';
  import Timeline from '../TimelinePane.svelte';
  import Fields from '../DataFieldsPane.svelte';
  let {document:initial,register,changed}:{document:Document;register:RegisterSaveGuard;changed(next:Document):void}=$props();
  let draft=$state<DraftContext>({document:untrack(()=>initial),documentRevision:4,editSequence:1,dirty:false});
  let selection=$state<EditorSelection>({elementIds:[],fieldId:'headline',segmentId:'in'});
  const panelProps=$derived({draft,selection,service:{}as EditorService,data:{},preview:undefined,onSelectionChange:(next:EditorSelection)=>selection=next,onDocumentChange:(document:Document)=>{draft={...draft,document,editSequence:draft.editSequence+1,dirty:true};changed(document);},onPreviewData:()=>{},onPreviewCommand:()=>{}});
</script>
<Timeline {...panelProps} registerSaveGuard={register} />
<Fields {...panelProps} registerSaveGuard={register} />

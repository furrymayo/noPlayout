<script lang="ts">
  import {onMount} from 'svelte';
  import Edit from '../../Edit.svelte';
  import {EditorWorkspace} from '../../store.svelte';
  import type {EditorService} from '../../../../shared/editor-ui';
  import type {Document} from '../../../../shared/designed';
  import type {LibraryRow} from '../../../../shared/editor-api';
  import example from '../../../../../fixtures/designed/contract-example/document.json';
  const document=structuredClone(example)as Document;document.editor={elements:{}};
  const rows:LibraryRow[]=[{id:'compact-designed',documentId:document.id,kind:'designed',name:'Long library graphic name '.repeat(8),revision:4,warnings:[],usedInRundownItems:3},{id:'compact-unbroken',documentId:document.id,kind:'designed',name:'UnbrokenGraphicName'.repeat(15),revision:4,warnings:[],usedInRundownItems:1}];
  const handlers:Partial<EditorService>={documentGet:async()=>({ok:true,value:{id:document.id,document,revision:4}}),libraryList:async()=>({ok:true,value:rows}),fontsList:async()=>({ok:true,value:[]}),importZip:async()=>({ok:true,value:{rows:[],issues:[]}}),exportPrepare:async input=>({ok:true,value:{jobId:'compact-export',documentId:document.id,documentRevision:input.body.documentRevision,requestId:input.body.requestId,checklist:{manifestValid:'pass',noExternalDependencies:'pass',thumbnailRendered:'pass',fontEmbedding:'pass'},issues:[]}})};
  const service=new Proxy(handlers,{get:(target,key)=>target[key as keyof EditorService]??(async()=>({ok:false,error:{type:'about:blank',status:503,title:'Compact fixture unavailable'}}))})as EditorService;
  const editor=new EditorWorkspace(service,()=>1);
  onMount(()=>{void editor.select({documentId:document.id,libraryGraphicId:'compact-designed',elementIds:['title'],segmentId:'in'});return()=>editor.stopPreview();});
</script>
<div class="fixture-note">U2 compact layout fixture · real Edit panels, typed services · no live engine/CEF/NDI</div>
<div class="stage"><Edit {editor} linkService={{inspect:async()=>({ok:true,value:{showId:null,uses:[],breaks:[]}})}} /></div>
<style>.fixture-note{height:28px;padding:4px 12px;background:var(--bg);color:var(--warn);font-size:var(--size-small);}.stage{height:calc(100vh - 28px);min-width:0;overflow:hidden;}</style>

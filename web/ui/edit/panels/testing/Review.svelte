<script lang="ts">
  // Test-only composition, never imported by App.svelte. All service responses below
  // are labelled fixtures. These screens are not CEF/NDI or live-engine evidence.
  import {untrack} from 'svelte';
  import example from '../../../../../fixtures/designed/contract-example/document.json';
  import {gddSchema,type Data,type Document} from '../../../../shared/designed';
  import type {EditorService,EditorSelection,DraftContext} from '../../../../shared/editor-ui';
  import type {CodedMetadata,ExportState,LibraryRow,PreviewStatus} from '../../../../shared/editor-api';
  import {editorPanels} from '../index';
  import type {EditorScrubPoint} from '../../canvas/evaluation';
  const {DataFieldsPane,TimelinePane,LibraryPane,CodedPane,ImportExportDialogs,FontImport}=editorPanels;
  import {createLinkImpactService} from '../../fields/link-service';
  import type {RegisterSaveGuard} from '../../fields/links';
  const mode=untrack(()=>new URLSearchParams(location.search).get('state')??'fields');
  let draft=$state<DraftContext>({document:structuredClone(example) as Document,documentRevision:4,editSequence:9,dirty:false});
  let selection=$state<EditorSelection>({libraryGraphicId:'local',documentId:example.id,elementIds:['title'],fieldId:'headline'}),data=$state<Data>({});
  let coded=$state<CodedMetadata>({name:'Example coded',defaults:{headline:'Home'}});
  let cursor=$state<EditorScrubPoint>();
  const commands:unknown[]=[],calls:unknown[]=[];const guards:Array<()=>Promise<boolean>>=[];let saves=0;
  let pending=$state({fields:false,timeline:false,coded:false});
  const dirty=$derived(draft.dirty||Object.values(pending).some(Boolean));
  const register:RegisterSaveGuard=fn=>{guards.push(fn);return()=>{const index=guards.indexOf(fn);if(index>=0)guards.splice(index,1);};};
  async function save(){for(const guard of [...guards])if(!await guard())return;saves++;draft={...draft,dirty:false};}
  const preview=$derived<PreviewStatus|undefined>(mode==='offline'?undefined:{sourceKind:'designed',state:'running',leaseId:'test-lease',documentRevision:draft.documentRevision,editSequence:draft.editSequence,requestId:'test-load',draftHash:'a'.repeat(64),segmentId:'in',timeMs:0,paused:true,loop:false});
  const rows:LibraryRow[]=[{id:'local',documentId:example.id,kind:'designed',name:'Lower third',revision:4,warnings:[],thumbnailUrl:'/api/v1/u2-test-thumbnail',usedInRundownItems:3},{id:'coded',kind:'coded',name:'Example coded',revision:4,warnings:[{reasonCode:'thumbnail',where:'Thumbnail',reason:'No thumbnail'}],usedInRundownItems:1}];
  const bytes=new Blob(['U2 component fixture; NOT an OGraf package'],{type:'application/zip'});
  const checks={manifestValid:'pass',noExternalDependencies:'pass',thumbnailRendered:'pass',fontEmbedding:mode==='font-warning'?'warning':'pass'}as const;
  const exportState:ExportState={jobId:'fixture-job',documentId:example.id,documentRevision:4,requestId:'fixture-export',checklist:checks,issues:mode==='font-warning'?[{reasonCode:'font',where:'Font',reason:'Font "Example Sans" can\'t be embedded (licence forbids it). The package will use a fallback font on other systems.'}]:[],...(mode==='font-warning'?{}:{artifact:{artifactId:'fixture-artifact',hash:'c'.repeat(64),byteLength:bytes.size,mediaType:'application/zip',downloadUrl:'/api/v1/editor/artifacts/fixture-artifact'}})};
  const responses:Partial<EditorService>={
    libraryList:async()=>({ok:true,value:rows}),
    libraryRename:async input=>{calls.push(input);return{ok:true,value:{...rows[0],name:input.body.name,revision:5}};},
    libraryDuplicate:async input=>{calls.push(input);return{ok:true,value:{...rows[0],id:'copy',name:input.body.name,revision:0}};},
    libraryDelete:async input=>{calls.push(input);return{ok:true,value:{id:input.params.id}};},
    documentCreate:async input=>{calls.push(input);return{ok:true,value:{id:input.body.document.id,revision:0,document:input.body.document}};},
    exportPrepare:async input=>{calls.push(input);return{ok:true,value:{...exportState,requestId:input.body.requestId,checklist:{...checks,fontEmbedding:'pass'},artifact:{artifactId:'fixture-artifact',hash:'c'.repeat(64),byteLength:bytes.size,mediaType:'application/zip',downloadUrl:'/api/v1/editor/artifacts/fixture-artifact'}}};},
    artifactDownload:async input=>{calls.push(input);return{ok:true,value:bytes};},
    importZip:async input=>{calls.push({kind:'importZip',size:input.body.file.size});return{ok:false,error:{type:'about:blank',status:422,title:'Refused',issues:[{reasonCode:'fixture',where:'Manifest',reason:"'stepCount' must be a number — found text",schemaPath:'/stepCount',technical:'Found text'}]}};},
    importFolder:async input=>{calls.push(input);return{ok:true,value:{rows,issues:[]}};},
  };
  const service=new Proxy(responses,{get:(target,key)=>target[key as keyof EditorService]??(async()=>({ok:false,error:{type:'about:blank',status:503,title:'Fixture unavailable'}}))})as EditorService;
  const linked={fieldId:'headline',fieldLabel:'Headline',itemId:'019b0000-0000-7000-8000-000000000201',itemName:'Scorebug',takeId:10,variableId:'019b0000-0000-7000-8000-000000000105',variableName:'Home score',variableType:'text' as const,format:'identity' as const,resolves:true};
  // Real Response adapter, explicitly fixture-generated body, NOT a running E service.
  const linkService=createLinkImpactService(async(_path,init)=>{
    const {draft:document}=JSON.parse(init.body as string)as{draft:Document};
    return new Response(JSON.stringify({showId:'019b0000-0000-7000-8000-000000000001',uses:[linked],breaks:document.fields.some(f=>f.id==='headline')?[]:[{...linked,control:'id',detail:'headlineChanged',fieldKind:null}]}),{headers:{'content-type':'application/json'}});
  });
  const props=$derived({draft,selection,service,data,preview,onSelectionChange:(next:EditorSelection)=>selection=next,onDocumentChange:(document:Document)=>{draft={...draft,document,dirty:true,editSequence:draft.editSequence+1};},onPreviewData:(next:Data)=>data=next,onPreviewCommand:(command:unknown)=>commands.push(command)});
  $effect(()=>{(window as unknown as {__u2Review:unknown}).__u2Review={snapshot:()=>({document:$state.snapshot(draft.document),coded:$state.snapshot(coded),cursor:$state.snapshot(cursor),dirty,calls,commands,saves}),save};});
</script>
<div class="review-label">U2 component review fixture · typed mock services · no live engine, CEF or NDI</div>
<div class="layout">
  <aside class="library"><LibraryPane {rows} {service} {selection} onSelectionChange={next=>selection=next} /></aside>
  <main>
    <header><strong>{mode==='coded'?'Example coded':'Lower third'}</strong><span>{mode==='coded'?'Coded':'Designed'}</span><button data-testid="review-save" onclick={save}>Save</button><ImportExportDialogs {service} {selection} onSelectionChange={next=>selection=next} onLibraryChange={()=>{}} exportContext={{dirty,revision:draft.documentRevision}} onSaveFirst={()=>{void save();}} issues={mode==='import-errors'?[{reasonCode:'schema',where:'Manifest',reason:"'stepCount' must be a number — found text",technical:'Found text',schemaPath:'/stepCount'},{reasonCode:'missing',where:'Module',reason:'The module file is missing.'}]:[]} exportState={['export','font-warning'].includes(mode)?exportState:undefined} /></header>
    <div class="canvas"><span>{mode==='starting'?'⟳ Preview renderer starting… Usually a second or two. Outputs are not affected.':mode==='failed'?"Preview renderer didn't start. [ Try again ] · Details in Health":'No renderer in this component fixture. Graphic pixels are not simulated.'}</span></div>
    {#if mode!=='coded'}<div class="timeline"><TimelinePane {...props} scrubPoint={cursor} onScrubPoint={next=>cursor=next} registerSaveGuard={register} onPendingChange={next=>pending.timeline=next} /></div>{/if}
  </main>
  <aside class="fields">
    {#if mode==='coded'}<CodedPane graphic={{...rows[1],kind:'coded'}} metadata={coded} detail={{id:'coded',name:'Example coded',manifestId:'coded-portable',thumbnails:[],current:'b'.repeat(64),manifestUrl:'/library/coded.json',versions:[],manifest:{id:'coded-portable',name:'Example coded',stepCount:3,schema:gddSchema(draft.document)}}} {selection} {service} preview={preview?{...preview,sourceKind:'coded'}:undefined} onSelectionChange={next=>selection=next} onCodedMetadataChange={next=>{coded=next;draft={...draft,dirty:true};}} onPreviewCommand={command=>commands.push(command)} registerSaveGuard={register} onPendingChange={next=>pending.coded=next} linkedUses={[linked]} />
    {:else}<DataFieldsPane {...props} linkService={mode==='links'?linkService:undefined} registerSaveGuard={register} onPendingChange={next=>pending.fields=next} />{/if}
  </aside>
</div>
{#if mode==='fonts'}<div class="font-review"><FontImport {service} onImported={()=>{}} /></div>{/if}
<style>
  .review-label{height:32px;padding:6px 16px;color:var(--warn);background:var(--bg);font-size:var(--size-small);}
  .layout{display:grid;grid-template-columns:260px minmax(0,1fr) 340px;height:calc(100vh - 32px);overflow:hidden;}
  aside{min-width:0;overflow:hidden;border-right:1px solid var(--border);}main{min-width:0;display:flex;flex-direction:column;overflow:hidden;}
  header{display:flex;align-items:center;flex-wrap:wrap;gap:var(--space-3);padding:var(--space-3);background:var(--surface-1);border-bottom:1px solid var(--border);}
  .canvas{display:grid;place-items:center;flex:1;min-height:120px;background:black;color:var(--text-2);padding:var(--space-6);text-align:center;}
  .timeline{height:400px;overflow:hidden;}.font-review{position:fixed;top:160px;left:420px;width:600px;background:var(--surface-2);padding:var(--space-5);}
</style>

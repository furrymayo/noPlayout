<script lang="ts">
  // Screenshot-only composition. Real Edit/TopBar, explicit mock services and JPEG pixels.
  // Never imported by the application; no live engine, native picker, CEF or NDI.
  import {onMount} from 'svelte';
  import Edit from '../ui/edit/Edit.svelte';
  import TopBar from '../ui/shell/TopBar.svelte';
  import {EditorWorkspace} from '../ui/edit/store.svelte';
  import {configureApi} from '../ui/lib/api';
  import {store} from '../ui/lib/store.svelte';
  import {defaultSettings} from '../ui/settings/fixtures';
  import {gddSchema,type Document, type FontRecord} from '../shared/designed';
  import type {EditorService} from '../shared/editor-ui';
  import type {LibraryRow,PreviewStatus,MonitorFrame,Issue,ExportPreparation} from '../shared/editor-api';
  import type {LinkImpactService,LinkedUse} from '../ui/edit/fields/links';
  import example from '../../fixtures/designed/contract-example/document.json';
  import '../ui/tokens.css';

  const mode=new URLSearchParams(location.search).get('state')??'s31-designed';
  const fontMode=mode.startsWith('f-');
  const emptyFonts=fontMode;
  const design=structuredClone(example)as Document;
  design.name='Lower third';design.editor={elements:{}};
  design.fields[0].label='Player name';design.fields[0].default='PLAYER NAME';
  design.fields.find(f=>f.id==='accent')!.default='#ffffff';
  const root=design.elements.find(e=>e.id==='root')!;root.name='Lower third';
  const bar=design.elements.find(e=>e.id==='bar')!;bar.bindings={};bar.transform={...bar.transform,x:180,y:700,width:1480,height:220};
  const title=design.elements.find(e=>e.id==='title')!;title.name='Name';title.transform={...title.transform,x:230,y:720,width:1140,height:80};
  const detail=design.elements.find(e=>e.id==='list-title')!;detail.name='Detail';detail.transform={...detail.transform,x:230,y:820,width:1140,height:70};
  const logo=design.elements.find(e=>e.id==='logo')!;logo.transform={...logo.transform,x:1480,y:730,width:150,height:150};
  const clock=design.elements.find(e=>e.id==='timer')!;clock.transform={...clock.transform,x:1430,y:200,width:300,height:80};
  design.segments[0].tracks.find(t=>t.elementId==='bar')!.keyframes.at(-1)!.value=180;
  let fonts:FontRecord[]=structuredClone(design.fonts);
  if(emptyFonts){design.elements=[];design.fields=[];design.fonts=[];design.assets={};design.segments.forEach(s=>s.tracks=[]);design.actions=[];design.updateTransitions=[];fonts=[];}
  const importedFont:FontRecord={...structuredClone(example.fonts[0])as FontRecord,hash:'b'.repeat(64),family:'Example Sans',weight:700,extension:'otf',mediaType:'font/otf',embedding:{...example.fonts[0].embedding,verdict:'allowed',licence:'attested'}}as FontRecord;
  const warning:Issue={reasonCode:'thumbnailMissing',where:'Thumbnail',reason:'No thumbnail'};
  const rows:LibraryRow[]=[{id:'designed',documentId:design.id,kind:'designed',name:design.name,revision:4,warnings:mode==='s34-import-warning'?[warning]:[],thumbnailUrl:'/api/v1/edit-screens-thumbnail',usedInRundownItems:3},{id:'coded',kind:'coded',name:'Scorebug',revision:4,warnings:[],usedInRundownItems:0},{id:'matchup',kind:'coded',name:'Matchup',revision:4,warnings:[],usedInRundownItems:0}];
  const codedDetail={id:'coded',name:'Scorebug',manifestId:'scorebug-example',current:'c'.repeat(64),manifestUrl:'/library/scorebug/manifest.json',versions:[],thumbnails:[],manifest:{id:'scorebug-example',name:'Scorebug',stepCount:2,schema:gddSchema({...design,fields:[design.fields[0],design.fields[2]].filter(Boolean)})}};
  const calls:unknown[]=[];
  const ok=<T,>(value:T)=>({ok:true as const,value});
  const failed=(issues?:Issue[])=>({ok:false as const,error:{type:'about:blank',status:422,title:'Mock request refusal',...(issues?{issues}:{})}});
  const importIssues:Issue[]=[{reasonCode:'manifestSchema',where:'manifest.ograf.json',reason:'A manifest setting has the wrong type: it must be a number. Details shows which one.',technical:'Expected number, found text.',schemaPath:'/stepCount'},{reasonCode:'mainMissing',where:'manifest.ograf.json',reason:"The graphic's main file (main module) is missing, or is outside the package.",schemaPath:'/main'}];
  const previewIssue:Issue=mode==='s35-stopped-protect'?{reasonCode:'overBudget',where:'Preview',reason:'Preview stopped to protect playout.',technical:'Mock budget refusal; no actual resource pressure.'}:{reasonCode:'assetMissing',where:'assets/mock-image.png',reason:'An image this graphic uses is missing.',technical:'Mock asset resolver refusal.'};
  const saveIssue:Issue={reasonCode:'thumbnailUnavailable',where:'Package',reason:"The thumbnail couldn't be captured from the preview. Wait until the preview shows the graphic, then Save again.",technical:'Mock thumbnail capture refusal.'};

  // Make an explicitly labelled MOCK raster with the browser canvas, NOT the Designed evaluator.
  const mockCanvas=document.createElement('canvas');mockCanvas.width=1920;mockCanvas.height=1080;
  const ctx=mockCanvas.getContext('2d')!;
  ctx.fillStyle='#14242d';ctx.fillRect(0,0,1920,1080);
  ctx.strokeStyle='#24414e';for(let x=0;x<1920;x+=120){ctx.beginPath();ctx.moveTo(x,0);ctx.lineTo(x,1080);ctx.stroke();}
  ctx.fillStyle='#8baab8';ctx.font='28px sans-serif';ctx.fillText('MOCK CANVAS IMAGE · NOT A LIVE CEF FRAME',180,150);
  ctx.fillStyle='#123abc';ctx.fillRect(180,700,1480,220);ctx.fillStyle='#ffffff';ctx.font='bold 48px sans-serif';ctx.fillText('PLAYER NAME',230,785);
  ctx.font='32px sans-serif';ctx.fillText('Guard · #23',230,865);ctx.font='48px monospace';ctx.fillText('1:05',1430,260);
  ctx.strokeStyle='#ffffff';ctx.strokeRect(1480,730,150,150);ctx.font='26px sans-serif';ctx.fillText('LOGO',1515,815);
  if(emptyFonts){ctx.fillStyle='#14242d';ctx.fillRect(0,0,1920,1080);ctx.fillStyle='#8baab8';ctx.font='28px sans-serif';ctx.fillText('MOCK EMPTY GRAPHIC · NOT A LIVE CEF FRAME',180,150);}
  const jpeg=mockCanvas.toDataURL('image/jpeg',0.9);
  const referenceCanvas=document.createElement('canvas');referenceCanvas.width=1920;referenceCanvas.height=1080;
  const ref=referenceCanvas.getContext('2d')!;ref.fillStyle='#405d30';ref.fillRect(0,0,1920,1080);ref.strokeStyle='#cee2c0';ref.lineWidth=8;ref.strokeRect(120,220,1680,700);ref.beginPath();ref.moveTo(960,220);ref.lineTo(960,920);ref.stroke();ref.font='32px sans-serif';ref.fillStyle='#ffffff';ref.fillText('MOCK REFERENCE STILL',700,580);
  const referencePng=referenceCanvas.toDataURL('image/png');
  const pngBlob=()=>fetch(referencePng).then(response=>response.blob());
  if(mode==='s32-toolbar')design.editor!.referenceImage={hash:'d'.repeat(64),mediaType:'image/png',extension:'png',opacity:0.5};

  let status:PreviewStatus|undefined,seq=0;
  let waiting:((frame:MonitorFrame|undefined)=>void)|undefined;
  const pendingFrames:MonitorFrame[]=[];
  const enqueue=(frame:MonitorFrame)=>{if(waiting){const next=waiting;waiting=undefined;next(frame);}else pendingFrames.push(frame);};
  function running(body:{documentRevision:number;editSequence:number;requestId:string},sourceKind:'designed'|'coded',timeMs=500):PreviewStatus{
    status={...body,sourceKind,state:'running',leaseId:'mock-lease',draftHash:'a'.repeat(64),segmentId:'in',timeMs,paused:true,loop:false};
    const live=status;
    requestAnimationFrame(()=>enqueue({...live,frameSeq:++seq,raster:design.raster,mediaType:'image/jpeg',frameUrl:jpeg}as MonitorFrame));
    return live;
  }
  async function load(body:Parameters<EditorService['previewLoad']>[0]['body'],sourceKind:'designed'|'coded'){
    if(mode==='s11-preview-issues'||mode==='s35-stopped-protect')return failed([previewIssue]);
    return ok(running(body,sourceKind));
  }
  const exportReply=(body:{documentRevision?:number;graphicRevision?:number;requestId:string;allowFontFallback:boolean}):ExportPreparation=>{
    const fontWarning=(mode==='s34-export-font'||mode==='s34-export-accepted')&&!body.allowFontFallback;
    return {jobId:'mock-export',documentId:design.id,documentRevision:4,requestId:body.requestId,checklist:{manifestValid:'pass',noExternalDependencies:'pass',thumbnailRendered:'pass',fontEmbedding:fontWarning?'warning':'pass'},issues:fontWarning?[{reasonCode:'fontFallback',where:'Font',reason:'Font "Example Sans" can\'t be embedded (licence forbids it). The package will use a fallback font on other systems.'}]:[],...(fontWarning?{}:{artifact:{artifactId:'mock-prepared',hash:'e'.repeat(64),byteLength:3,mediaType:'application/zip',downloadUrl:'/api/v1/editor/artifacts/mock-prepared'}})};
  };
  const handlers:Partial<EditorService>={
    libraryList:async()=>ok(emptyFonts?[]:rows),fontsList:async()=>ok(fonts),
    documentGet:async()=>ok({id:design.id,document:structuredClone(design),revision:4}),
    documentSave:async input=>{calls.push({method:'documentSave'});return mode==='s11-save-issues'?failed([saveIssue]):ok({id:input.body.id,document:input.body,revision:5});},
    previewStart:async input=>{
      if(mode==='s35-starting')return new Promise(()=>{});
      if(mode==='s35-didnt-start')return {ok:false,error:{type:'about:blank',status:503,title:"Preview renderer didn't start."}};
      return ok({...input.body,state:'starting',leaseId:'mock-lease'}as PreviewStatus);
    },
    previewLoad:async({body})=>load(body,'designed'),
    previewLoadCoded:async({body})=>load(body as unknown as Parameters<EditorService['previewLoad']>[0]['body'],'coded'),
    previewFrames:async({signal})=>ok({async *[Symbol.asyncIterator](){
      const abort=()=>{waiting?.(undefined);waiting=undefined;};signal?.addEventListener('abort',abort,{once:true});
      try{while(!signal?.aborted){const frame=pendingFrames.shift()??await new Promise<MonitorFrame|undefined>(resolve=>waiting=resolve);if(!frame)break;yield frame;}}
      finally{signal?.removeEventListener('abort',abort);}
    }}),
    previewRenew:async()=>ok(status!),previewStop:async({body})=>ok({...body,sourceKind:status?.sourceKind??'designed',state:'stopped'}as PreviewStatus),
    previewSeek:async({body})=>ok(running(body,'designed',body.timeMs)),
    previewPlay:async({body})=>ok(running(body,'designed')),previewPause:async({body})=>ok(running(body,'designed')),
    previewLoop:async({body})=>ok(running(body,'designed')),previewSetData:async({body})=>ok(running(body,'designed')),previewPlayCoded:async({body})=>ok(running(body,'coded')),previewPresentation:async({body})=>ok(running(body,'designed')),
    exportPrepare:async({body})=>ok(exportReply(body)),
    importZip:async()=>failed(importIssues),libraryLocation:async()=>ok({resourceId:`library-${'f'.repeat(64)}`}),
    fontUpload:async({body})=>{calls.push({method:'fontUpload',name:body.file instanceof File?body.file.name:undefined,redistributionConfirmed:body.redistributionConfirmed});if(!body.redistributionConfirmed)return failed();fonts=[importedFont];return ok(importedFont);},
    referenceDownload:async()=>ok(await pngBlob()),referenceUpload:async()=>ok({hash:'d'.repeat(64),asset:{mediaType:'image/png',extension:'png'}}),
  };
  const service=new Proxy(handlers,{get:(target,key)=>target[key as keyof EditorService]??(async()=>failed())})as EditorService;
  configureApi({origin:()=>location.origin,fetch:async input=>{
    if(new URL(String(input),location.href).pathname==='/api/v1/library/coded')return new Response(JSON.stringify(codedDetail),{headers:{'content-type':'application/json'}});
    throw new Error('Unexpected non-mocked API request');
  }});
  store.settings.document=defaultSettings();
  store.engine.state='running';store.link='live';
  const editor=new EditorWorkspace(service,()=>store.generation);
  const linked:LinkedUse={fieldId:'headline',fieldLabel:'Player name',itemId:'mock-item',itemName:'Scorebug',takeId:10,variableId:'mock-variable',variableName:'Home score',variableType:'text',format:'identity',resolves:true};
  const linkService:LinkImpactService={inspect:async document=>ok({showId:'mock-show',uses:mode.startsWith('s36-')?[linked]:[],breaks:mode.startsWith('s36-')&&!document.fields.some(f=>f.id==='headline')?[{...linked,reason:'the id changes',control:'id'}]:[]})};
  const listeners=new Set<(event:{payload:{requestId:string;phase:string;budgetMs:number}})=>void>();
  const bridge={
    async listen(_name:string,callback:(event:{payload:{requestId:string;phase:string;budgetMs:number}})=>void){listeners.add(callback);return()=>listeners.delete(callback);},
    async invoke(command:string,args:Record<string,unknown>={}){
      calls.push({method:command});
      if(command==='reveal_editor_resource')throw {code:'revealTimeout'};
      if(command==='export_to_folder'){
        if(mode==='s10-native-cancelled')return 'cancelled';
        if(mode==='s10-native-dismissed')return 'dismissed';
        if(mode==='s10-native-error')throw {code:'write'};
        if(mode==='s10-native-saving')for(const listener of listeners)listener({payload:{requestId:String(args.requestId),phase:'writing',budgetMs:124000}});
        return new Promise(()=>{});
      }
      if(command==='copy_text')return null;
      throw new Error('Unexpected screenshot IPC request');
    },
  };
  // Used only by the screenshot server's virtual core/event mocks, never real Tauri.
  (window as unknown as {__editScreensBridge:typeof bridge}).__editScreensBridge=bridge;
  let ready=$state(false);
  onMount(()=>{
    void (async()=>{
      if(!(emptyFonts&&mode!=='f-font-refusal')){
        await editor.refresh();
        await editor.select(mode==='s33-coded'?{libraryGraphicId:'coded',elementIds:[]}:{documentId:design.id,libraryGraphicId:'designed',elementIds:emptyFonts||mode==='s32-elements'?[]:['title'],fieldId:'headline',segmentId:'in'});
      }
      ready=true;
    })();
    (window as unknown as {__editScreens:unknown}).__editScreens={editor,calls,mode,snapshot:()=>({mode,calls,fonts:editor.fonts.length,elements:editor.draft?.document.elements,selection:editor.selection,preview:editor.preview,hasFrame:!!editor.frame}),ready:()=>ready};
    return()=>editor.setVisible(false);
  });
</script>
<div class="stage">
  <TopBar screen="edit" now={()=>new Date('2026-12-15T12:00:00Z')} />
  <div class="evidence-label">UI review fixture · mock services and mock canvas image · not live CEF, native dialogs or NDI</div>
  <main>{#if ready}<Edit {editor} {linkService} />{/if}</main>
</div>
<style>
  .stage{height:100vh;display:flex;flex-direction:column;overflow:hidden;}
  .evidence-label{flex:none;padding:3px 12px;font-size:var(--size-small);color:var(--warn);background:var(--bg);}
  main{flex:1;min-height:0;overflow:hidden;}
</style>

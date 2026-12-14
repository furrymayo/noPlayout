// UF design review: real Edit components and gestures with typed mock services.
// Like the existing browser/screenshot harness: Vite, bundled UI tokens, Playwright Chromium.
// No engine, native picker, CEF or NDI acceptance is claimed.
// Usage (from web/): node browser-tests/uf-screens.mjs <absolute evidence directory>
import fs from 'node:fs/promises';
import path from 'node:path';
import assert from 'node:assert/strict';
import {fileURLToPath} from 'node:url';
import {execFileSync} from 'node:child_process';
import {createServer} from 'vite';
import {chromium} from 'playwright';
const web=path.resolve(path.dirname(fileURLToPath(import.meta.url)),'..'),root=path.dirname(web);
const out=process.argv[2];assert.ok(out&&path.isAbsolute(out),'Supply an absolute evidence directory');
const head=execFileSync('git',['rev-parse','HEAD'],{cwd:root,encoding:'utf8'}).trim();
const example=JSON.parse(await fs.readFile(path.join(root,'fixtures/designed/contract-example/document.json'),'utf8'));
const html=`<!doctype html><html><head><meta charset="utf-8"><title>UF font controls review</title></head><body><div id="root" style="height:100vh;display:flex;flex-direction:column"></div><script type="module">
import {mount,flushSync} from 'svelte';import Edit from '/edit/Edit.svelte';import TopBar from '/shell/TopBar.svelte';
import {EditorWorkspace} from '/edit/store.svelte.ts';import {store} from '/lib/store.svelte.ts';import {defaultSettings} from '/settings/fixtures.ts';import '/tokens.css';
const design=${JSON.stringify(example)};design.name='New graphic';design.elements=[];design.fields=[];design.segments=design.segments.map(s=>({...s,tracks:[]}));design.updateTransitions=[];design.actions=[];design.fonts=[];design.editor={elements:{}};
const font={...${JSON.stringify(example.fonts[0])},hash:'b'.repeat(64),family:'Example Sans',weight:700,embedding:{...${JSON.stringify(example.fonts[0].embedding)},verdict:'allowed',licence:'attested'}};
let fonts=[],uploads=[];const refused=async()=>({ok:false,error:{type:'about:blank',status:503,title:'Fixture unavailable'}});
const service=new Proxy({libraryList:async()=>({ok:true,value:[]}),fontsList:async()=>({ok:true,value:fonts}),documentGet:async()=>({ok:true,value:{id:design.id,document:design,revision:1}}),previewStart:refused,fontUpload:async({body})=>{uploads.push({name:body.file.name,redistributionConfirmed:body.redistributionConfirmed});if(body.redistributionConfirmed!==true)return refused();fonts=[font];return{ok:true,value:font};}},{get:(target,key)=>target[key]??refused});
store.settings.document=defaultSettings();const editor=new EditorWorkspace(service,()=>store.generation);
if(new URL(location.href).searchParams.has('graphic'))await editor.select({documentId:design.id,elementIds:[]});
mount(TopBar,{target:document.querySelector('#root'),props:{screen:'edit',now:()=>new Date('2026-12-14T12:00:00Z')}});
const main=document.createElement('main');main.style.cssText='flex:1;min-height:0;overflow:auto';document.querySelector('#root').append(main);
mount(Edit,{target:main,props:{editor,linkService:{inspect:async()=>({ok:true,value:{showId:null,uses:[],breaks:[]}})}}});flushSync();
window.ufReview={uploads,snapshot:()=>({fonts:editor.fonts.length,elements:editor.draft?.document.elements,selection:editor.selection})};
</script></body></html>`;
const server=await createServer({configFile:path.join(web,'vite.config.ts'),root:path.join(web,'ui'),server:{host:'127.0.0.1',port:0},logLevel:'warn',plugins:[{name:'uf-review',configureServer(s){s.middlewares.use('/uf-review',async(_req,res)=>{res.setHeader('Content-Type','text/html');res.end(await s.transformIndexHtml('/uf-review',html));});}}]});
const screens=[],errors=[];let browser;
await fs.mkdir(out,{recursive:true});
try{
 await server.listen();const address=server.httpServer.address();assert.ok(address&&typeof address!=='string');
 browser=await chromium.launch({headless:true});
 for(const size of [{width:1280,height:800},{width:1920,height:1080}]){
  const page=await browser.newPage({viewport:size,deviceScaleFactor:1});page.on('pageerror',e=>errors.push(e.message));
  const go=async(graphic=false)=>{await page.goto(`http://127.0.0.1:${address.port}/uf-review${graphic?'?graphic=1':''}`);await page.getByTestId('library-fonts').waitFor();await page.evaluate(()=>document.fonts.ready);};
  const shot=async state=>{
   for(const control of await page.locator('[data-testid="library-fonts"] > summary, [data-testid="refusal-import-font"], [data-testid="import-font-dialog"]').all()){
    const b=await control.boundingBox();assert.ok(b&&b.x>=0&&b.y>=0&&b.x+b.width<=size.width&&b.y+b.height<=size.height,`${state}: named control clipped`);
   }
   const filename=`${state}-${size.width}x${size.height}.png`;await page.screenshot({path:path.join(out,filename),animations:'disabled'});screens.push({filename,state,...size,evidence:'real Chromium UI with mock services; not engine/CEF/NDI'});console.log(`Captured ${filename}`);
  };
  await go();assert.equal(await page.getByTestId('library-fonts').evaluate(el=>el.open),true);await shot('f1-empty');
  await page.getByTestId('library-import-font').click();assert.equal(await page.getByTestId('import-font-permission').isChecked(),false);assert.equal(await page.getByTestId('import-font-confirm').isDisabled(),true);await shot('f4-open');
  await page.getByTestId('import-font-file').setInputFiles({name:'ExampleSans-Bold.otf',mimeType:'font/otf',buffer:Buffer.from('mock font upload, not font decoding')});
  await page.getByTestId('import-font-permission').check();await shot('f4-ready');await page.getByTestId('import-font-confirm').click();await page.getByTestId('import-font-dialog').waitFor({state:'detached'});
  assert.equal(await page.getByTestId('library-fonts').evaluate(el=>el.open),true);assert.match(await page.getByTestId('library-fonts').textContent(),/Example Sans · 700/);assert.equal((await page.evaluate(()=>window.ufReview.uploads[0])).redistributionConfirmed,true);await shot('f1-with-fonts');
  await go(true);await page.getByTestId('add-text').click();await page.getByTestId('refusal-import-font').waitFor();await shot('f2-refusal');await page.getByTestId('refusal-import-font').click();await page.getByTestId('import-font-cancel').click();assert.equal((await page.evaluate(()=>window.ufReview.snapshot())).elements.length,0);
  await page.close();
 }
 assert.deepEqual(errors,[]);
 for(const screen of screens){const b=await fs.readFile(path.join(out,screen.filename));assert.equal(b.subarray(0,8).toString('hex'),'89504e470d0a1a0a');assert.equal(b.readUInt32BE(16),screen.width);assert.equal(b.readUInt32BE(20),screen.height);}
 await fs.writeFile(path.join(out,'manifest.json'),JSON.stringify({head,screens,pageErrors:errors,notExercised:['native file picker','actual font decoding/upload','CEF preview','NDI','M2 co-load','Usopp approval']},null,2)+'\n');
 console.log(`Captured ${screens.length} PNGs; bounds, dimensions, request tick and cancel checks passed; no page errors.`);
}finally{await browser?.close();await server.close();}

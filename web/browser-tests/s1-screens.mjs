// S1 review evidence against the built UI, with every engine HTTP/socket endpoint faked.
// Usage: node web/browser-tests/s1-screens.mjs. No engine, native output or external server.
import fs from 'node:fs/promises';
import http from 'node:http';
import path from 'node:path';
import os from 'node:os';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';
import { fieldKind, formatsFor } from '../ui/lib/variable-format.ts';
import ts from 'typescript';
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const out = process.env.NOPLAYOUT_S1_SCREENS ?? path.join(os.homedir(), 'OrgWork/engineering/t_aad45744/screens');
const pkg = path.join(root, 'fixtures/basketball-ograf-package');
const source = await fs.readFile(path.join(root, 'web/ui/lib/__fixtures__/engine-wire.ts'), 'utf8');
const js = ts.transpileModule(source, { compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ES2022 } }).outputText;
const wire = await import(`data:text/javascript;base64,${Buffer.from(js).toString('base64')}`);
const showFixture = JSON.parse(await fs.readFile(path.join(root, 'fixtures/test-shows/basketball.show.json'), 'utf8'));
const manifests = {};
for (const dir of await fs.readdir(pkg)) {
  if (!dir.startsWith('bball-')) continue;
  manifests[dir] = JSON.parse(await fs.readFile(path.join(pkg, dir, `${dir}.ograf.json`), 'utf8'));
}
const mime = { '.html':'text/html', '.js':'text/javascript', '.mjs':'text/javascript', '.css':'text/css', '.json':'application/json', '.woff2':'font/woff2', '.png':'image/png', '.svg':'image/svg+xml' };
const server = http.createServer(async (req,res) => {
  try {
    const pathname = decodeURIComponent(new URL(req.url, 'http://localhost').pathname);
    if (pathname === '/render.html') { res.writeHead(200, {'content-type':'text/html'}); res.end('<!doctype html><html><body></body></html>'); return; }
    const base = pathname.startsWith('/package/') ? pkg : path.join(root,'web/dist/ui');
    const relative = pathname.startsWith('/package/') ? pathname.slice(9) : pathname === '/' ? 'index.html' : pathname.slice(1);
    const file = path.resolve(base,relative);
    if (!file.startsWith(`${base}${path.sep}`)) throw new Error('outside static root');
    res.writeHead(200,{'content-type':mime[path.extname(file)] ?? 'application/octet-stream'}); res.end(await fs.readFile(file));
  } catch { res.writeHead(404); res.end(); }
});
await new Promise(resolve => server.listen(0,'localhost',resolve));
const origin = `http://localhost:${server.address().port}`;
let browser;
const manifestLines = [];
const errors = [];
const fixedMs = Date.UTC(2026,11,8,19,47,12), nowUs = fixedMs * 1000;
function variables() {
  let id = 0;
  const common = (name, subLabel = null) => ({ id:`00000000-0000-7000-8000-${String(++id).padStart(12,'0')}`, name, subLabel, remoteName:name.toLowerCase().replaceAll(' ','-'),inPlayout:true });
  const number = (name,value,max=999,start=0,subLabel=null) => ({...common(name,subLabel),type:'number',start,value,min:0,max,steps:max === 999 ? [-1,1,2,3] : [-1,1],display:String(value)});
  const text = (name,value,quickValues,start=value) => ({...common(name),type:'text',start,value,quickValues,display:value});
  const clock = (name,valueMs,resetValuesMs,follows=null) => ({...common(name),type:'clock',direction:'down',running:true,valueMs,resetValuesMs,follows,tenthsUnderMinute:true,anchorServerUs:nowUs,display:name === 'Game clock' ? '7:43' : '18.0'});
  const game = clock('Game clock',463000,[1200000]);
  return [game,clock('Shot clock',18000,[30000,20000],game.id),number('Home score',44,999,0,'CSU'),number('Away score',38,999,0,'RIV'),text('Period','2ND',['1ST','2ND','3RD','4TH','OT'],'1ST'),number('Home fouls',4,50),number('Away fouls',6,50),number('Home timeouts left',3,8,4),number('Away timeouts left',4,8,4),text('Possession','Home',['None','Away','Home'],'None'),{...common('Show fouls'),type:'yesNo',start:false,value:true,display:'Yes'}, {...text('Sponsor line','PRESENTED BY ACME',[],''),inPlayout:false},{...common('Home bonus'),type:'yesNo',start:false,value:false,display:'No'}];
}
function fixture() {
  const doc = structuredClone(showFixture); doc.schemaVersion=2; doc.name='Riverton at Central State'; doc.variables=[];
  const byName = {Sponsor:'bball-sponsor-bug',Matchup:'bball-matchup',Scorebug:'bball-scorebug','#23 Mitchell':'bball-lower-third','#11 Carter':'bball-lower-third',Ticker:'bball-ticker','Board · Timeout':'bball-lower-third'};
  for (const i of doc.items) {
    const key = byName[i.name] ?? 'bball-lower-third';
    i.graphic.id=key; i.graphic.versionHash='s1-review'; i.links={};i.hiddenActions=[];
    i.data={...Object.fromEntries(Object.entries(manifests[key].schema.properties).filter(([,p]) => 'default' in p).map(([k,p]) => [k,p.default])),...i.data};
    if (i.takeId===12) {i.name='L3 · #11 Carter';i.data.detail='GUARD • JUNIOR • 14.2 PPG';}
  }
  const vars=variables(), byRemote = Object.fromEntries(vars.map(v => [v.remoteName,v]));
  const bug=doc.items.find(i => i.takeId===10), carter=doc.items.find(i => i.takeId===12);
  Object.assign(bug.data,{homeAbbr:'CSU',awayAbbr:'RIV',homeScore:44,awayScore:38,gameClock:'7:43',shotClock:'18',period:'2ND',clockRunning:false});
  const bindings={homeScore:'home-score',awayScore:'away-score',gameClock:'game-clock',shotClock:'shot-clock',period:'period',homeFouls:'home-fouls',awayFouls:'away-fouls',homeTimeouts:'home-timeouts-left',awayTimeouts:'away-timeouts-left',possession:'possession',showFouls:'show-fouls'};
  for (const [key,remote] of Object.entries(bindings)) if (manifests['bball-scorebug'].schema.properties[key]) bug.links[key]={variableId:byRemote[remote].id,format:remote.includes('clock') ? remote === 'game-clock' ? 'mss' : 'seconds' : remote === 'possession' ? 'match-choice' : 'identity'};
  bug.hiddenActions=['addPoints','startClock','stopClock','setClock','resetShotClock'];
  return {doc,vars,bug,carter,byRemote};
}
async function graphicFrame(key,data) {
  const page=await browser.newPage({viewport:{width:1920,height:1080}});
  await page.goto(`${origin}/render.html`);
  await page.evaluate(async ({origin,key,data}) => {
    document.body.innerHTML='';document.body.style.cssText='margin:0;background:repeating-conic-gradient(#1a1d22 0% 25%,#23272d 0% 50%) 0 0 / 128px 128px;width:1920px;height:1080px';
    const {default:Graphic}=await import(`${origin}/package/${key}/graphic.mjs`);
    customElements.define('review-graphic',Graphic);
    const el=document.createElement('review-graphic');el.style.cssText='position:absolute;inset:0;display:block';document.body.append(el);
    await el.load({data});await el.playAction({skipAnimation:true});await document.fonts.ready;
  },{origin,key,data});
  const image=await page.screenshot({type:'jpeg',quality:90});await page.close();return image;
}
const states = [
  ['p04','playout'],['p05','limit'],['p05','out-of-range'],['p05','quick-values'],['p05','yes-no'],['p05','clock-running'],['p05','clock-stopped'],['p05','set-clock'],
  ['p06','table-menu'],['p07','new-number'],['p07','edit-shot-clock'],['p07','delete-home-score'],['p07','reset-game'],
  ['p08','more-fields-rail'],['p09','picker'],['p09','clock-format'],['p10','typed'],['p10','linked'],['p10','typing-linked'],['p10','linked-format'],['p10','deleted-notice'],['p10','tag-menu'],
  ['p11','first-link-info'],['p11','choose-actions'],['p11','hidden-list'],['p11','strip-after-hiding'],['p06','remote-control'],['p06','settings-nav'],
];
try {
  await fs.mkdir(out,{recursive:true});browser=await chromium.launch({headless:true});
  const base=fixture();
  const programFrame=await graphicFrame('bball-scorebug',base.bug.data), carterFrame=await graphicFrame('bball-lower-third',base.carter.data);
  for (const width of [1920,1440]) for (const [mock,state] of states) {
    const context=await browser.newContext({viewport:{width,height:width===1920?1080:900}}),page=await context.newPage();
    page.on('pageerror',e => errors.push(`${state}: ${e.message}`));
    const f=fixture();let rev=10, documentRevision=1,eventSocket;
    const serverNow={utcUs:nowUs,mono:{run:'review',us:0}};
    const selected = ['playout','limit','out-of-range','quick-values','yes-no','clock-running','clock-stopped','set-clock'].includes(state) ? f.carter : f.bug;
    if (state==='limit') Object.assign(f.byRemote['away-score'],{value:0,display:'0'});
    if (state==='clock-stopped') { f.byRemote['game-clock'].running=false;f.byRemote['shot-clock'].running=false; }
    if (['picker','typed'].includes(state)) delete f.bug.links.homeScore;
    if (['first-link-info','choose-actions'].includes(state)) f.bug.hiddenActions=[];
    let snapshot;
    const emit=(kind,payload) => {eventSocket?.send(JSON.stringify({epoch:'a'.repeat(32),rev:++rev,kind,payload}));};
    const graphics=Object.values(manifests).map(m => ({id:m.id,manifestId:m.id,name:m.name,current:'s1-review',versions:[],manifestUrl:`/package/${m.id}/${m.id}.ograf.json`,thumbnails:[]}));
    function refresh() {
      snapshot={...structuredClone(wire.snapshot),rev,serverNow,variables:f.vars,show:{id:f.doc.id,name:f.doc.name,revision:documentRevision},selected:selected.id,
        tally:f.doc.items.map(i => ({itemId:i.id,takeId:i.takeId,name:i.name,onAir:i===f.bug?[{channel:'1',layer:1}]:[],cued:i===selected?['1']:[]})),
        channels:{'1':{renderer:'active',cued:{itemId:selected.id,takeId:selected.takeId,name:selected.name,layer:selected.target.layer,phase:'loaded'},onAir:[{takeSeq:1,layer:1,instanceId:'review',generation:1,label:'10 Scorebug',graphicName:f.bug.name,itemId:f.bug.id,takeId:10,phase:'loaded',step:0,stepCount:1,atEnd:true,journalLen:1}]}}};
    }
    refresh();
    function change(item) {
      const payload={revision:++documentRevision,kind:'edit',affectedItems:[item.id],insertedItems:[],removedItems:[],orderChanged:false,takeIdRemap:[],items:[item]};
      refresh();emit('show',payload);return payload;
    }
    await page.addInitScript(({nowUs,collapsed,more,prompt,bugId}) => {
      Object.defineProperty(performance,'now',{value:()=>0});Object.defineProperty(performance,'timeOrigin',{value:nowUs/1000});
      localStorage.setItem('noplayout.s1.variables-collapsed',JSON.stringify(collapsed));
      localStorage.setItem(`noplayout.s1.more-fields.${bugId}`,JSON.stringify(more));
      if (!prompt) localStorage.setItem(`noplayout.s1.first-link.${bugId}`,'true');
    },{nowUs,collapsed:!['playout','limit','out-of-range','quick-values','yes-no','clock-running','clock-stopped','set-clock'].includes(state),more:['more-fields-rail','clock-format','linked-format'].includes(state),prompt:['first-link-info','choose-actions'].includes(state),bugId:f.bug.id});
    await page.routeWebSocket('**/ws/**',ws => {
      if (new URL(ws.url()).pathname==='/ws/events') {eventSocket=ws;ws.send(JSON.stringify({epoch:'a'.repeat(32),rev,kind:'snapshot',payload:snapshot}));}
      else if (ws.url().includes('/ws/monitor/')) {ws.send(ws.url().includes('/preview') && selected===f.carter ? carterFrame : programFrame);}
    });
    await page.route('**/*',async route => {
      const request=route.request(),url=new URL(request.url()),p=url.pathname,method=request.method(),body=request.postDataJSON();
      if (url.port!=='8686') return route.continue();
      let reply,status=200;
      if (p==='/api/v1/settings') reply=wire.settings;
      else if (p==='/api/v1/health') reply={...wire.listening,remote:{eventClients:1,httpRequestsPerMin:0}};
      else if (p==='/api/v1/playout') {refresh();reply=snapshot;}
      else if (p==='/api/v1/rundown') reply=f.doc;
      else if (p==='/api/v1/library') reply={graphics};
      else if (p.startsWith('/api/v1/library/')) {const id=p.split('/').at(-1);reply={...graphics.find(g=>g.id===id),manifest:manifests[id]};}
      else if (p==='/api/v1/restore') reply={offer:null};
      else if (p==='/api/v1/variables' && method==='GET') reply={rev,serverNow,variables:f.vars};
      else if (p==='/api/v1/variables' && method==='POST') {
        const v={...body,id:body.id??'00000000-0000-7000-8000-999999999999',remoteName:body.remoteName??body.name.toLowerCase().replaceAll(' ','-'),subLabel:body.subLabel??null,inPlayout:body.inPlayout??true,value:body.value??body.start,display:String(body.value??body.start)};
        f.vars.push(v);emit('variableChanged',{id:v.id,serverNow,variable:v});reply=v;
      } else if (p.includes('/links/')) {
        const parts=p.split('/'),item=f.doc.items.find(i=>i.id===parts[5]),key=decodeURIComponent(parts[7]);
        if (method==='DELETE') delete item.links[key];else { const variable=f.vars.find(v=>v.id===body.variableId); const kind=fieldKind(manifests[item.graphic.id].schema.properties[key]); item.links[key]={...body,format:body.format??formatsFor(variable.type,kind)[0]}; }reply=change(item);
      } else if (p.endsWith('/hidden-actions')) {const item=f.doc.items.find(i=>i.id===p.split('/')[5]);item.hiddenActions=body.actionIds;reply=change(item);}
      else if (p.startsWith('/api/v1/variables/')) {
        const remote=p.split('/')[4],v=f.vars.find(v=>v.remoteName===remote);
        if (remote==='reset-all') reply={rev,serverNow,variables:f.vars};
        else if (!v) {status=404;reply={title:'Not found',status};}
        else if (method==='DELETE') {
          const unlinked=[];for(const item of f.doc.items)for(const [key,l]of Object.entries(item.links))if(l.variableId===v.id){unlinked.push({itemId:item.id,fieldKey:key});delete item.links[key];change(item);}
          f.vars=f.vars.filter(x=>x!==v);reply={id:v.id,unlinked};emit('variableDeleted',reply);
        } else {
          if (method==='PATCH') Object.assign(v,body);
          else if (p.endsWith('/start')) v.running=true;else if(p.endsWith('/stop'))v.running=false;
          else if (p.endsWith('/set')) {if(v.type==='number' && body.value>v.max){status=422;reply={title:'Highest is 999',status,kind:'invalid'};}else{v.value=body.value;v.display=String(body.value);}}
          else if(p.endsWith('/add')){v.value+=body.by;v.display=String(v.value);}
          if(!reply){reply=v;emit('variableChanged',{id:v.id,serverNow,variable:v});}
        }
      } else {status=501;reply={title:'Not implemented until linked fields (S1-links)',status};}
      await route.fulfill({status,json:reply,headers:{'access-control-allow-origin':'*','etag':'"1"'}});
    });
    const route = ['table-menu','new-number','edit-shot-clock','delete-home-score','reset-game'].includes(state)?'datasources':state==='remote-control'?'settings/remote':state==='settings-nav'?'settings/general':'playout';
    await page.goto(`${origin}/?token=review-fixture#/`+route);
    await page.getByTestId(route==='playout'?'data-panel':'page').waitFor();
    if(route==='playout') await page.locator('[data-testid="field-firstName"], [data-testid="field-homeScore"]').first().waitFor();
    const row=remote=>page.locator(`[data-variable="${remote}"]`),field=key=>page.getByTestId(`field-${key}`);
    if(state==='out-of-range'){await row('home-score').getByRole('button',{name:'44',exact:true}).click();await row('home-score').getByRole('textbox').fill('1044');await page.keyboard.press('Enter');}
    if(state==='limit')await row('away-score').getByText('−1',{exact:true}).hover();
    if(state==='yes-no')await row('show-fouls').scrollIntoViewIfNeeded();
    if(state==='quick-values')await row('period').scrollIntoViewIfNeeded();
    if(state==='set-clock')await row('game-clock').getByRole('button',{name:'Set…',exact:true}).click();
    if(['table-menu','edit-shot-clock','delete-home-score'].includes(state))await page.getByRole('button',{name:`${state==='edit-shot-clock'?'Shot clock':'Home score'} ⋯`,exact:true}).click();
    if(state==='new-number')await page.getByRole('button',{name:'＋ New variable',exact:true}).click();
    if(state==='edit-shot-clock')await page.getByRole('button',{name:'Edit…',exact:true}).click();
    if(state==='delete-home-score')await page.getByRole('button',{name:'Delete…',exact:true}).click();
    if(state==='reset-game')await page.getByRole('button',{name:'Reset for a new game…',exact:true}).click();
    if(state==='picker')await page.getByRole('button',{name:'Home score · ⇄ Link…',exact:true}).click();
    if(state==='clock-format'){await field('gameClock').locator('..').getByRole('button',{name:/⇄ Game clock/}).click();await page.getByRole('button',{name:'Format ▸',exact:true}).click();}
    if(state==='typing-linked')await field('homeScore').getByRole('textbox').fill('46');
    if(state==='tag-menu')await field('homeScore').locator('..').getByRole('button',{name:'⇄ Home score ▾',exact:true}).click();
    if(state==='deleted-notice') {
      delete f.bug.links.homeScore;change(f.bug);f.vars=f.vars.filter(v=>v.remoteName!=='home-score');emit('variableDeleted',{id:f.byRemote['home-score'].id,unlinked:[{itemId:f.bug.id,fieldKey:'homeScore'}]});
      await page.getByText(/Was linked to Home score/).waitFor();
    }
    if(state==='choose-actions')await page.getByRole('button',{name:'Choose…',exact:true}).click();
    if(state==='hidden-list')await page.getByRole('button',{name:/▸ 5 hidden actions/}).scrollIntoViewIfNeeded();
    // Scroll the real panel, not a restyled copy: the evidence must actually show its named state.
    if(state==='more-fields-rail')await page.getByRole('button',{name:/▾ More fields/}).evaluate(el=>el.scrollIntoView({block:'start'}));
    if(state==='linked-format')await field('gameClock').locator('..').scrollIntoViewIfNeeded();
    if(['typing-linked','deleted-notice'].includes(state))await field('homeScore').locator('..').scrollIntoViewIfNeeded();
    if(state==='first-link-info')await page.getByTestId('first-link-info').scrollIntoViewIfNeeded();
    if(state==='out-of-range')await row('home-score').scrollIntoViewIfNeeded();
    const required = state==='more-fields-rail' ? page.getByRole('button',{name:/▾ More fields/})
      : state==='first-link-info' ? page.getByRole('button',{name:'Not now',exact:true})
      : state==='linked-format' ? field('gameClock')
      : state==='deleted-notice' ? page.getByText(/Was linked to Home score/)
      : null;
    if(required) {
      const box=await required.boundingBox();
      if(!box || box.y<0 || box.y+box.height>page.viewportSize().height)throw new Error(`${state}-${width}: named state is outside the screenshot`);
    }
    await page.evaluate(()=>document.fonts.ready);
    const filename=`${mock}-${state}-${width}.png`;
    await page.screenshot({path:path.join(out,filename),animations:'disabled'});manifestLines.push(`${filename} → ${mock} · ${state}`);
    await context.close();
  }
  await fs.writeFile(path.join(out,'MANIFEST.md'),manifestLines.join('\n')+'\n');
  if(errors.length)throw new Error(errors.join('\n'));
  console.log(`Captured ${manifestLines.length} screens; MANIFEST.md written. All engine HTTP and sockets were faked.`);
} finally {await browser?.close();await new Promise(resolve=>server.close(resolve));}

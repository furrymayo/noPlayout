// Foreground real-browser component checks and labelled Usopp review screenshots.
// Not F1–F7/Tauri/CEF/NDI: this explicitly uses Review.svelte's typed test services.
import fs from 'node:fs/promises';
import path from 'node:path';
import assert from 'node:assert/strict';
import { fileURLToPath } from 'node:url';
import { createServer } from 'vite';
import { chromium, webkit } from 'playwright';
const here=path.dirname(fileURLToPath(import.meta.url));
const web=path.resolve(here,'../../../..'),repo=path.dirname(web);
const out=process.argv[2];if(!out)throw new Error('Pass an absolute evidence directory');
await fs.mkdir(out,{recursive:true});
const png=await fs.readFile(path.join(repo,'fixtures/designed/contract-example/assets/9f2d716007711a324942a2702010d33b6c986b3c6614deb09963b99476e8e7e3.png'));
const server=await createServer({configFile:path.join(web,'vite.config.ts'),server:{port:0,fs:{allow:[repo]}},plugins:[{name:'u2-test-thumbnail',configureServer(server){server.middlewares.use((req,res,next)=>{if(req.url!=='/api/v1/u2-test-thumbnail')return next();res.setHeader('Content-Type','image/png');res.end(png);});}}]});
const results=[];let failures=0;
try{
  await server.listen();const base=server.resolvedUrls.local[0];
  for(const [name,type]of[['chromium',chromium],['webkit',webkit]]){
    let browser;
    try{
      browser=await type.launch();const page=await browser.newPage({viewport:{width:1920,height:1080},deviceScaleFactor:1,acceptDownloads:true});
      const errors=[];page.on('pageerror',e=>errors.push(e.message));
      const go=async state=>{await page.goto(new URL(`edit/panels/testing/review.html?state=${state}`,base).href);await page.getByTestId('u2-library').waitFor();await page.evaluate(()=>document.fonts.ready);};
      const shot=async state=>{await page.screenshot({path:path.join(out,`${name}-${state}.png`),fullPage:false});};
      await go('offline');assert.equal(await page.getByTestId('u2-scrub').isEnabled(),true);assert.equal(await page.getByTestId('u2-play').isDisabled(),true);await page.getByTestId('u2-scrub').focus();await page.getByTestId('u2-scrub').press('ArrowRight');
      const offline=await page.evaluate(()=>window.__u2Review.snapshot());assert.equal(offline.cursor.timeMs,1);assert.equal(offline.cursor.documentId,offline.document.id);assert.deepEqual(offline.commands,[]);assert.equal(offline.dirty,false);await shot('offline-cursor');
      await go('fields');await page.getByTestId('u2-field-default').fill('Guarded headline');await page.getByTestId('u2-duration').fill('750');await page.getByTestId('u2-key-value').fill('0.75');await page.getByTestId('review-save').click();
      await page.waitForFunction(()=>window.__u2Review.snapshot().saves===1);const saved=await page.evaluate(()=>window.__u2Review.snapshot());assert.equal(saved.document.fields[0].default,'Guarded headline');assert.equal(saved.document.segments[0].durationMs,750);assert.equal(saved.document.segments[0].tracks[0].keyframes[0].value,0.75);assert.equal(saved.dirty,false);await shot('ordered-save');
      await page.getByTestId('u2-library-new').click();await page.getByTestId('u2-library-dialog').waitFor();await shot('library-new');await page.getByTestId('u2-library-cancel').click();
      await page.getByTestId('u2-library-menu-local').click();for(const action of ['rename','duplicate','delete']){await page.getByTestId(`u2-library-${action}-local`).click();await page.getByTestId('u2-library-dialog').waitFor();await shot(`library-${action}`);await page.getByTestId('u2-library-cancel').click();}
      await go('fields');await page.getByTestId('u2-field-new-kind').selectOption('number');await page.getByTestId('u2-field-add').click();
      const added=await page.evaluate(()=>window.__u2Review.snapshot().document.fields.at(-1).id);await page.getByTestId(`u2-field-select-${added}`).click();
      await page.getByTestId('u2-field-label').fill('Home points');await page.getByTestId('u2-field-default').fill('12');await page.getByTestId('u2-field-apply').click();
      assert.equal(await page.evaluate(()=>window.__u2Review.snapshot().document.fields.at(-1).default),12);
      await shot('fields');await page.getByTestId('u2-field-advanced').locator(':scope > summary').click();await shot('fields-advanced');
      await page.getByTestId('u2-binding-element').locator('option').first().waitFor({state:'attached'});
      await page.getByTestId('u2-bindings').locator(':scope > summary').click();await page.getByTestId('u2-binding-element').selectOption('title');await page.getByTestId('u2-binding-property').selectOption('text');await page.getByTestId('u2-binding-field').selectOption('names');
      await page.getByTestId('u2-binding-index').fill('0');await page.getByTestId('u2-binding-apply').click();
      assert.deepEqual(await page.evaluate(()=>window.__u2Review.snapshot().document.elements.find(e=>e.id==='title').bindings.text),{fieldId:'names',index:0});
      await go('timeline');await page.getByTestId('u2-step-add').click();
      assert.equal(await page.evaluate(()=>window.__u2Review.snapshot().document.segments.filter(s=>s.kind==='step').length),2);
      await page.getByTestId('u2-track-property').selectOption('rotation');await page.getByTestId('u2-track-add').click();
      await page.getByTestId('u2-key-easing').selectOption('cubic-bezier');await page.getByTestId('u2-key-advanced').locator(':scope > summary').click();await page.getByTestId('u2-key-time').fill('250');await page.getByTestId('u2-key-curve-0').fill('0.3');await page.getByTestId('u2-key-apply').click();
      assert.deepEqual(await page.evaluate(()=>window.__u2Review.snapshot().document.segments[0].tracks.at(-1).keyframes[0].easing.controlPoints),[0.3,0.1,0.25,1]);
      await page.getByTestId('u2-pause').click();await page.getByTestId('u2-loop').check();await shot('timeline');
      assert.ok((await page.evaluate(()=>window.__u2Review.snapshot().commands)).some(c=>c.kind==='loop'&&c.enabled));
      await go('coded');await page.getByTestId('u2-coded-step-2').click();assert.equal(await page.getByTestId('u2-scrub').count(),0);await shot('coded');await page.getByTestId('u2-coded-name').fill('Edited coded');await page.getByTestId('review-save').click();await page.waitForFunction(()=>window.__u2Review.snapshot().saves===1);assert.equal(await page.evaluate(()=>window.__u2Review.snapshot().coded.name),'Edited coded');assert.equal(await page.evaluate(()=>window.__u2Review.snapshot().dirty),false);
      await go('import-errors');await page.getByTestId('u2-import-errors').waitFor();await shot('import-errors');await page.getByTestId('u2-import-details').locator(':scope > summary').click();await shot('import-details');await page.keyboard.press('Escape');assert.equal(await page.getByTestId('u2-import-errors').count(),0);
      await go('font-warning');await page.getByTestId('u2-export-dialog').waitFor();assert.equal(await page.getByTestId('u2-export-download').isDisabled(),true);await shot('font-warning');await page.getByTestId('u2-export-anyway').click();await page.getByTestId('u2-export-download').waitFor();
      await page.waitForFunction(()=>!document.querySelector('[data-testid="u2-export-download"]').disabled);await shot('export-ready');
      const downloaded=page.waitForEvent('download');await page.getByTestId('u2-export-download').click();const download=await downloaded;await download.saveAs(path.join(out,`${name}-fixture-download.zip`));
      assert.equal(await fs.readFile(path.join(out,`${name}-fixture-download.zip`),'utf8'),'U2 component fixture; NOT an OGraf package');
      await go('fields');await page.getByTestId('u2-field-add').click();await page.locator('main [data-testid="u2-export-open"]').click();await page.getByTestId('u2-save-first-dialog').waitFor();await shot('save-first');
      for(const state of['starting','failed','running','fonts']){await go(state);await shot(state);}
      await go('links');await page.getByTestId('u2-link-tag-headline').waitFor();await page.getByTestId('u2-link-tag-headline').locator(':scope > summary').click();await shot('links-popover');await page.getByTestId('u2-link-close-headline').click();await page.getByTestId('u2-field-advanced').locator(':scope > summary').click();await page.getByTestId('u2-field-id').fill('headlineChanged');await page.getByTestId('u2-link-inline-id').waitFor();await shot('links-warning');await page.getByTestId('u2-field-apply').click();await page.getByTestId('review-save').click();await page.getByTestId('u2-link-save-dialog').waitFor();await shot('links-save-confirm');await page.getByTestId('u2-link-save-cancel').click();
      assert.equal(await page.evaluate(()=>window.__u2Review.snapshot().saves),0);assert.deepEqual(errors,[]);results.push({browser:name,status:'PASS',viewport:'1920x1080',evidenceClass:'component fixture, not live engine/CEF/NDI',pageErrors:errors});console.log(`${name}: PASS real browser controls, typed fixture only`);
    }catch(error){failures++;results.push({browser:name,status:'FAIL',error:String(error)});console.error(`${name}: FAIL ${error}`);}finally{await browser?.close();}
  }
}finally{await server.close();await fs.writeFile(path.join(out,'browser-results.json'),JSON.stringify({results,failures},null,2));}
if(failures)process.exitCode=1;

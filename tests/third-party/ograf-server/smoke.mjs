// Apply Robin's finished API/browser recipe. Local-only; no noPlayout host shim.
// Usage: node smoke.mjs <base-url> <F7.zip> <expectations.json> <new-output-dir>
import { createRequire } from 'node:module';
import { readFileSync, mkdirSync, writeFileSync } from 'node:fs';
import { resolve, dirname } from 'node:path';
import { createHash } from 'node:crypto';
import assert from 'node:assert/strict';
import {allowRequest,stockLogo,verifyAuthoring} from './smoke-proof.mjs';
const require = createRequire(new URL('../../../web/package.json', import.meta.url));
const { chromium } = require('playwright');
const [base, archive, expectedPath, out] = process.argv.slice(2);
assert(base && archive && expectedPath && out, 'four explicit arguments required');
const origin = new URL(base);
assert(origin.protocol === 'http:' && (origin.hostname === 'localhost' || origin.hostname.startsWith('127.')), 'local-only HTTP server required');
const expected = JSON.parse(readFileSync(expectedPath, 'utf8'));
const bytes = readFileSync(archive);
verifyAuthoring(expected);
assert(expected.exportSha256 === createHash('sha256').update(bytes).digest('hex'), 'export differs from authoring receipt');
assert(expected.graphicId && expected.data && expected.update && expected.actionId && Array.isArray(expected.stages), 'complete F7 expectation inventory required');
assert.deepEqual(expected.stages.map((s) => s.name), ['empty', 'load', 'play', 'step', 'update', 'action', 'stop', 'clear']);
mkdirSync(out, {recursive: false});
const report = { fixture: 'M5-F7', sourceCommit: '7a5bc8876d434df1cc3d05624c865aa8dfab39d2', verdict: 'FAIL', stages: [], errors: [], blockedRequests: [], onlineHostLogoStatus:null };
let browser;
try {
  const upload = new FormData();
  upload.append('graphic', new Blob([bytes], {type: 'application/zip'}), 'f7.zip');
  const response = await fetch(new URL('/api/serverApi/internal/graphics/graphic', base), { method: 'POST', body: upload });
  assert(response.ok, 'F7 upload failed');
  browser = await chromium.launch();
  report.browser = browser.version();
  const page = await browser.newPage({viewport:{width:1920,height:1080}});
  page.on('pageerror', (error) => report.errors.push(error.message));
  page.on('console', (message) => { if (message.type() === 'error') report.errors.push(message.text()); });
  page.on('response',response=>{if(stockLogo(response.url()))report.onlineHostLogoStatus=response.status();});
  await page.route('**/*', (route) => {
    const url = new URL(route.request().url());
    const allowed=allowRequest(url.href,route.request().resourceType(),origin.origin);
    if(!allowed)report.blockedRequests.push({kind:route.request().resourceType(),publicOrigin:url.origin,path:url.pathname,queryKeys:[...url.searchParams.keys()]});
    return allowed ? route.continue() : route.abort();
  });
  await page.goto(new URL('/renderer/default/?id=m5-f7&name=m5-f7', base).href);
  const api = new URL('/api/ograf/v1/', base).href;
  const call = async (method, path, body) => {
    const result = await fetch(api + path, {method,headers:{'content-type':'application/json'},body:body ? JSON.stringify(body):undefined});
    assert(result.ok, `${method} ${path} failed with ${result.status}`);
    const text = await result.text();return text ? JSON.parse(text):{};
  };
  let registered = false;
  for (let n=0;n<50;n++) {
    if (JSON.stringify(await call('GET','renderers')).includes('renderer-m5-f7')) {registered=true;break;}
    await new Promise((r)=>setTimeout(r,100));
  }
  assert(registered,'actual browser renderer did not register');
  assert(await page.evaluate(()=>!('v_noplayout' in window)), 'noPlayout host extension present');
  const probe=await browser.newPage();
  async function shot(name) {
    const stage=expected.stages.find((s)=>s.name===name);
    assert(stage && stage.png && stage.region, 'stage needs independent noPlayout PNG and content region');
    const reference=readFileSync(resolve(dirname(expectedPath),stage.png)).toString('base64');
    if(stage.captureIdentity)assert.equal(createHash('sha256').update(Buffer.from(reference,'base64')).digest('hex'),stage.captureIdentity.hash,'reference differs from independent CEF capture');
    // Two fresh browser captures, independently compared, not a cached JPEG or a hash-change proxy.
    for (let observation=0;observation<2;observation++) {
      await page.waitForTimeout(1000);
      const received=await page.screenshot({omitBackground:true});
      writeFileSync(resolve(out,`${name}-${observation}.png`),received);
      const metrics=await probe.evaluate(async({reference,actual,region})=>{
        async function decode(value) {
          const image=await createImageBitmap(await(await fetch('data:image/png;base64,'+value)).blob());
          const canvas=new OffscreenCanvas(image.width,image.height);const context=canvas.getContext('2d');
          context.drawImage(image,0,0);return {width:image.width,height:image.height,data:context.getImageData(0,0,image.width,image.height).data};
        }
        const a=await decode(reference),b=await decode(actual);
        if(a.width!==1920||a.height!==1080||b.width!==a.width||b.height!==a.height)throw new Error('raster mismatch');
        const [x,y,w,h]=region;
        if (![x,y,w,h].every(Number.isInteger)||x<0||y<0||w<=0||h<=0||x+w>a.width||y+h>a.height)throw new Error('invalid content region');
        let maxError=0,failed=0,opaque=0;
        for(let yy=y;yy<y+h;yy++)for(let xx=x;xx<x+w;xx++){
          const i=(yy*a.width+xx)*4;if(b.data[i+3])opaque++;
          for(let k=0;k<4;k++){const error=Math.abs(a.data[i+k]-b.data[i+k]);maxError=Math.max(maxError,error);if(error>2)failed++;}
        }
        return {maxError,failedComponents:failed,opaque};
      },{reference,actual:received.toString('base64'),region:stage.region});
      report.stages.push({name,observation,...metrics});
      assert.equal(metrics.failedComponents,0,`${name} differs from noPlayout reference`);
      assert.equal(metrics.opaque>0,stage.visible,`${name} content visibility differs`);
    }
  }
  const target={layerId:'layer-0'},prefix='renderers/renderer-m5-f7/target/graphicInstance/';
  await shot('empty');
  const load=await call('POST',prefix+'load',{renderTarget:target,graphicId:expected.graphicId,params:{data:expected.data}});
  const request=(params)=>({renderTarget:target,graphicInstanceId:load.graphicInstanceId,params});
  await shot('load');await call('POST',prefix+'playAction',request({}));await shot('play');
  await call('POST',prefix+'playAction',request({delta:1}));await shot('step');
  await call('POST',prefix+'updateAction',request({data:expected.update}));await shot('update');
  await call('POST',prefix+'customActions/'+encodeURIComponent(expected.actionId),request({payload:{}}));await shot('action');
  await call('POST',prefix+'stopAction',request({}));await shot('stop');
  await call('PUT',prefix+'clear',{filters:[{graphicInstanceId:load.graphicInstanceId}]});await shot('clear');
  assert.equal(report.errors.length,0,'browser console/page errors');report.verdict='PASS';
} catch(error) {report.errors.push(String(error));process.exitCode=1;}
finally {if(browser)await browser.close();writeFileSync(resolve(out,'result.json'),JSON.stringify(report,null,2)+'\n');}
console.log(`M5-F7 third-party ${report.verdict}`);

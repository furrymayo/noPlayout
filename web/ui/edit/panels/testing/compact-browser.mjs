// Real Chromium layout regression at 1280x800. Typed services, actual Edit/panels;
// no native picker, live engine, CEF or NDI claim. Run in foreground with evidence dir.
import {createServer} from 'vite';
import {chromium} from 'playwright';
import fs from 'node:fs/promises';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
const here=path.dirname(fileURLToPath(import.meta.url)),web=path.resolve(here,'../../../..'),repo=path.dirname(web),out=process.argv[2];
if(!out||!path.isAbsolute(out))throw new Error('Pass an absolute evidence directory');await fs.mkdir(out,{recursive:true});
const server=await createServer({root:path.join(web,'ui'),configFile:path.join(web,'vite.config.ts'),server:{port:0,fs:{allow:[repo]}}});
let browser;const results={viewport:'1280x800',scope:'real Edit/panels, typed service fixture; not live engine/CEF/NDI/native picker',status:'FAIL',checks:[],pageErrors:[]};
try{
 await server.listen();browser=await chromium.launch();const page=await browser.newPage({viewport:{width:1280,height:800}});page.on('pageerror',error=>results.pageErrors.push(error.message));
 await page.goto(new URL('edit/panels/testing/review.html?state=compact',server.resolvedUrls.local[0]).href);await page.getByTestId('u2-timeline').waitFor();await page.evaluate(()=>document.fonts.ready);
 const measure=()=>page.evaluate(()=>{
  const regions=[...document.querySelectorAll('[data-testid="u2-timeline"] .strip,[data-testid="u2-library"],[data-testid="u2-library"] .graphic,[data-testid="u2-transfer-controls"]')];
  return regions.map(node=>({region:node.getAttribute('data-testid')||node.className,width:node.clientWidth,contentWidth:node.scrollWidth,overflow:node.scrollWidth>node.clientWidth}));
 });
 results.checks.push({state:'initial',regions:await measure(),visibleNativeFiles:await page.locator('input[type="file"]').evaluateAll(nodes=>nodes.filter(n=>!n.hidden||n.getClientRects().length>0).map(n=>n.getAttribute('data-testid')))});
 await page.screenshot({path:path.join(out,'edit-1280.png')});
 const library=page.getByTestId('u2-library');await library.getByTestId('u2-library-select-compact-unbroken').scrollIntoViewIfNeeded();await page.screenshot({path:path.join(out,'library-long-row-1280.png')});
 await library.getByTestId('u2-import-zip').setInputFiles({name:'LongBroadcastGraphic'.repeat(10)+'.zip',mimeType:'application/zip',buffer:Buffer.from('explicit handler fixture, NOT an OGraf package')});
 await library.getByTestId('u2-import-zip-name').waitFor();results.checks.push({state:'long-picker-name',regions:await measure()});await page.screenshot({path:path.join(out,'chosen-file-1280.png')});
 await page.getByTestId('edit-export').click();await page.getByTestId('u2-export-dialog').waitFor();
 results.checks.push({state:'export-dialog',regions:await page.getByTestId('u2-export-dialog').evaluate(node=>[{region:'export-dialog',width:node.clientWidth,contentWidth:node.scrollWidth,overflow:node.scrollWidth>node.clientWidth}])});await page.screenshot({path:path.join(out,'export-1280.png')});
 const failures=results.checks.flatMap(c=>c.regions.filter(r=>r.overflow).map(r=>`${c.state}: ${r.region} ${r.contentWidth}>${r.width}`));
 for(const c of results.checks)if(c.visibleNativeFiles?.length)failures.push(`visible native file controls: ${c.visibleNativeFiles.join(',')}`);
 if(results.pageErrors.length)failures.push(...results.pageErrors);if(failures.length)throw new Error(failures.join('\n'));
 results.status='PASS';console.log('1280x800 containment: PASS; native file inputs hidden; no horizontal region clipping');
}finally{await browser?.close();await server.close();await fs.writeFile(path.join(out,'results.json'),JSON.stringify(results,null,2));}

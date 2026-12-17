// Full Edit design-review set. Real product components; explicit mock data/IPC/JPEG.
// Usage from web/: node browser-tests/edit-screens.mjs <absolute output directory> [state-id ...]
// No product CSS/DOM patches, native dialogs, CEF, NDI or timing acceptance.
import fs from 'node:fs/promises';
import path from 'node:path';
import assert from 'node:assert/strict';
import {fileURLToPath} from 'node:url';
import {execFileSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import {createServer} from 'vite';
import {chromium} from 'playwright';
const here=path.dirname(fileURLToPath(import.meta.url)),web=path.dirname(here),repo=path.dirname(web);
const out=process.argv[2];assert.ok(out&&path.isAbsolute(out),'Pass an absolute output directory');
const head=execFileSync('git',['rev-parse','HEAD'],{cwd:repo,encoding:'utf8'}).trim();
const dirty=execFileSync('git',['status','--porcelain'],{cwd:repo,encoding:'utf8'}).trim()!=='';
const id=name=>`[data-testid="${name}"]`;
const by=(page,name)=>page.getByTestId(name);
const popupBaselines=new WeakMap();
const click=async(page,name)=>{await by(page,name).click();};
const open=async(page,name)=>{const node=by(page,name);if(!await node.evaluate(el=>el.open))await node.locator(':scope > summary').click();};
const fontFile={name:'ExampleSans-Bold.otf',mimeType:'font/otf',buffer:Buffer.from('explicit mock font upload; no font decoding')};
const select=async(page,element)=>{await click(page,`element-${element}`);await page.waitForFunction(name=>window.__editScreens.snapshot().selection.elementIds[0]===name,element);};
const view=async(page,name)=>{await by(page,name).scrollIntoViewIfNeeded();};
const center=async(page,region,names)=>{await by(page,region).evaluate((pane,names)=>{const rects=names.map(name=>document.querySelector(`[data-testid="${name}"]`).getBoundingClientRect()),top=Math.min(...rects.map(r=>r.top)),bottom=Math.max(...rects.map(r=>r.bottom)),bounds=pane.getBoundingClientRect();pane.scrollBy(0,(top+bottom)/2-(bounds.top+pane.clientTop+pane.clientHeight/2));},names);};
const advancedView=page=>center(page,'properties-region',['property-rotation','property-anchorX','property-blend']);
const exportDialog=async page=>{await click(page,'edit-export');await by(page,'u2-export-dialog').waitFor();};
const nativeStart=async page=>{await exportDialog(page);await click(page,'u2-export-folder');await click(page,'u2-export-prepare');await by(page,'u2-export-download').waitFor({state:'visible'});await click(page,'u2-export-download');await page.waitForFunction(()=>window.__editScreens.snapshot().calls.some(call=>call.method==='export_to_folder'));};
const fontOpen=async page=>{await click(page,'library-import-font');await by(page,'import-font-dialog').waitFor();};
const fieldAdvanced=async(page,field)=>{await view(page,`u2-field-select-${field}`);await click(page,`u2-field-select-${field}`);await open(page,'u2-field-advanced');};
const scenarios=[];
const add=(state,section,how,controls,prepare=async()=>{},extra={})=>scenarios.push({state,section,how,controls,prepare,...extra});
add('s31-designed','UI.md §3.1–§3.2; review B1/B3/N1/N2','Default layout without scrolling: three Library rows, selected Text and Player name binding, independent Data fields, first two tracks and every diamond.',[id('u2-key-select-0-0'),id('u2-key-select-0-1'),id('u2-key-select-1-0'),id('u2-key-select-1-1'),id('u2-ruler'),id('properties')+' h2',id('property-font'),id('bound-text'),id('u2-data-fields')+' h2',id('u2-field-select-headline'),id('u2-field-add'),id('u2-library-select-designed'),id('u2-library-select-coded'),id('u2-library-select-matchup'),id('canvas-caption'),id('u2-segment-select-in'),id('u2-segment-select-step-1'),id('u2-segment-select-out')],async page=>{
 assert.match(await by(page,'element-title').textContent(),/🔗/);
 const mapping=await page.evaluate(()=>{const ruler=document.querySelector('[data-testid="u2-ruler"] .lane').getBoundingClientRect();return[0,1].map(i=>{const lane=document.querySelector(`[data-testid="u2-key-select-${i}-0"]`).parentElement.getBoundingClientRect();return{x:lane.x-ruler.x,width:lane.width-ruler.width};});});
 for(const value of mapping){assert.equal(value.x,0);assert.equal(value.width,0);}
 assert.equal(await page.locator('.edit > .timeline').evaluate(el=>el.scrollTop),0);
 if(page.viewportSize().width>=1800){assert.equal(await by(page,'u2-track-toggle').isVisible(),false);const form=await by(page,'u2-track-form').boundingBox(),keys=await by(page,'u2-key-add').boundingBox();assert.ok(form&&keys&&form.y+form.height<=keys.y,'Track form must precede keyframe tools');}
 else {assert.equal(await by(page,'u2-track-toggle').getAttribute('aria-expanded'),'false');const button=await by(page,'u2-track-toggle').boundingBox(),last=await by(page,'u2-track-select-1').boundingBox();assert.ok(button&&last&&button.x===last.x&&button.y>=last.y+last.height,'Compact Track button must follow the last label');}
});
add('s31-designed-track-open','UI.md §3.2; review R1','At 1280 use the single label-column + Track disclosure to open its inline Element/Property pair; at 1920 the pair is already first in the tools column. Choose Rotation without scrolling the timeline.',[id('u2-track-element'),id('u2-track-property'),id('u2-track-add'),id('u2-key-select-0-0'),id('u2-key-select-0-1'),id('u2-key-select-1-0'),id('u2-key-select-1-1')],async page=>{assert.equal(await page.locator('.edit > .timeline').evaluate(el=>el.scrollTop),0);if(page.viewportSize().width<1800)await click(page,'u2-track-toggle');await by(page,'u2-track-property').selectOption('rotation');assert.equal(await page.locator('.edit > .timeline').evaluate(el=>el.scrollTop),0);});
add('s31-designed-bound','UI.md §3.1–§3.2 (content companion)','Text content and binding now lead Properties; bound label is Player name.',[id('property-text'),id('bound-text')],async page=>{await view(page,'bound-text');assert.match(await by(page,'bound-text').textContent(),/← Player name/);});
add('s31-designed-fields','UI.md §3.1–§3.2 (field-list companion)','Scroll only the bounded field list to its later fields; + Field remains in the independent Data fields region.',[id('u2-data-fields')+' h2',id('u2-field-select-alignment'),id('u2-field-add')],async page=>{await view(page,'u2-field-select-alignment');});
add('s32-rect','UI.md §3.2; review N1/W1','Select Bar; gradient offsets are percentages while stored offsets stay normalized.',[id('fill-kind'),id('gradient-angle'),id('gradient-colour-0')],async page=>{await select(page,'bar');await center(page,'properties-region',['fill-kind','gradient-angle','gradient-colour-0']);});
add('s32-rect-border','UI.md §3.2 (scroll companion)','Select Bar; scroll Properties to border/corner radius.',[id('property-borderColour'),id('property-borderWidth'),id('property-radius')],async page=>{await select(page,'bar');await center(page,'properties-region',['property-borderColour','property-borderWidth','property-radius']);});
add('s32-image','UI.md §3.2','Select Logo in Elements; actual image Properties.',[id('image-file-button'),id('properties')+' .element-name'],page=>select(page,'logo'));
add('s32-image-fit','UI.md §3.2 (scroll companion)','Select Logo; scroll to image identity and Fit controls.',[id('property-assetHash'),id('property-fit')],async page=>{await select(page,'logo');await center(page,'properties-region',['property-assetHash','property-fit']);});
add('s32-clock','UI.md §3.2; review N1','Select Clock: driven-by/data-unit controls precede its direction, format, start time and geometry.',[id('clock-source'),id('clock-value-unit')],page=>select(page,'timer'));
add('s32-clock-font','UI.md §3.2; review N1 (font companion)','Preserve Clock font coverage after the approved content-first reorder: scroll only Properties to Font and paired Size/Weight.',[id('property-font'),id('property-fontSize'),id('property-fontWeight')],async page=>{await select(page,'timer');await center(page,'properties-region',['property-font','property-fontSize','property-fontWeight']);});
add('s32-bind','UI.md §3.2','Open the binding picker for X using its real chain button; scroll inside Properties only.',[id('binding-x'),id('bind-x')],async page=>{await click(page,'bind-x');await view(page,'binding-x');assert.equal(await by(page,'bind-x').getAttribute('aria-expanded'),'true');});
add('s32-advanced','UI.md §3.2','Expand Properties Advanced; centre Rotation/Anchor/Blend by scrolling the actual right pane.',[id('property-rotation'),id('property-blend'),id('property-anchorX')],async page=>{await open(page,'properties-advanced');await advancedView(page);});
add('s32-field-advanced','UI.md §3.2','Select number field; open Advanced, showing id/GDD/required/min/max.',[id('u2-field-id'),id('u2-field-gdd'),id('u2-field-required'),id('u2-field-min'),id('u2-field-max')],async page=>{await fieldAdvanced(page,'elapsed');await view(page,'u2-field-max');});
add('s32-field-advanced-choices','UI.md §3.2 (choice-field companion)','Select Choice field; open Advanced and its actual choices controls. Number min/max and Choice controls are mutually exclusive.',[id('u2-choice-value-0'),id('u2-choice-label-0')],async page=>{await fieldAdvanced(page,'alignment');await view(page,'u2-choice-label-0');});
add('s32-field-image','UI.md §3.2; review N5 (image-field companion)','Select the Image field and scroll its editor to the labelled image upload.',[id('u2-field-image-upload-button')],async page=>{await view(page,'u2-field-select-picture');await click(page,'u2-field-select-picture');await view(page,'u2-field-image-upload-button');});
add('s32-field-binding','UI.md §3.2; review N5 (binding companion)','Select the number field, open its Advanced section, and scroll inside Data fields to the relocated Bind disclosure.',[id('u2-bindings')+' > summary'],async page=>{await fieldAdvanced(page,'elapsed');await page.locator(`${id('u2-bindings')} > summary`).scrollIntoViewIfNeeded();assert.equal(await by(page,'u2-bindings').locator('..').getAttribute('data-testid'),'u2-field-advanced');});
add('s32-field-actions','UI.md §3.2; review N5 (actions companion)','Scroll only Data fields to the preview action buttons and their explanatory heading.',[id('u2-field-actions')],async page=>{await view(page,'u2-field-actions');assert.match(await by(page,'u2-field-actions').textContent(),/Try an action on the preview/);});
add('s32-toolbar','UI.md §3.2','Restore mock PNG reference through the service; toggle Grid and verify Safe/Grid/Ref on. Actual reference opacity is 0.5.',[id('safe-toggle'),id('grid-toggle'),id('reference-toggle'),id('zoom'),id('canvas-reference')],async page=>{await click(page,'grid-toggle');await by(page,'canvas-reference').waitFor();for(const name of ['safe-toggle','grid-toggle','reference-toggle'])assert.equal(await by(page,name).getAttribute('aria-pressed'),'true');assert.equal(await by(page,'canvas-reference').evaluate(el=>getComputedStyle(el).opacity),'0.5');});
add('s32-library-menu','UI.md §3.2; m5-wording §12 R3','Open the row menu: browser-only advice belongs under disabled Show file location, not under the Library header.',[id('u2-library-duplicate-designed'),id('u2-library-rename-designed'),id('u2-library-delete-designed'),id('u2-library-reveal-designed'),id('u2-library-reveal-caption-designed')],async page=>{await click(page,'u2-library-menu-designed');await view(page,'u2-library-reveal-caption-designed');assert.equal(await by(page,'u2-library-reveal-designed').getAttribute('title'),'Only available in the noPlayout desktop app.');assert.equal(await by(page,'u2-library-reveal-caption-designed').textContent(),'Desktop app only');assert.equal(await by(page,'u2-library').locator('.native-hint').count(),0);});
add('s32-elements','UI.md §3.2; review N4','Expanded group with Bar hidden and Name locked through actual SVG eye/lock controls.',[id('expand-root'),id('eye-bar'),id('lock-title')],async page=>{await click(page,'eye-bar');await click(page,'lock-title');assert.equal(await by(page,'eye-bar').getAttribute('aria-pressed'),'false');assert.equal(await by(page,'lock-title').getAttribute('aria-pressed'),'true');});
add('s32-library-import','UI.md §3.2; review B3','Open the real two-item Import menu with ArrowDown from its trigger.',[id('u2-library-import'),id('u2-import-menu-zip'),id('u2-import-menu-folder')],async page=>{await by(page,'u2-library-import').focus();await by(page,'u2-library-import').press('ArrowDown');await by(page,'u2-import-menu-zip').waitFor();});
add('s32-easing','UI.md §3.2','Scroll the actual timeline to Easing and open its native select popup; compare closed/open captures outside the select box.',[id('u2-key-easing')],async page=>{await view(page,'u2-key-easing');await by(page,'u2-key-easing').hover();popupBaselines.set(page,await page.screenshot({animations:'disabled'}));await by(page,'u2-key-easing').click();assert.equal(await by(page,'u2-key-easing').evaluate(el=>el.matches(':open')),true);},{popup:true});
add('s33-coded','UI.md §3.3; review N9','Mock Coded graphic; one banner above the canvas, real Name/Thumbnail/default controls and segment play buttons.',[id('u2-coded-name'),id('u2-coded-capture'),id('u2-coded-in'),id('u2-coded-step-1'),id('u2-coded-out'),'.coded-banner'],async page=>{assert.equal(await by(page,'edit-toolbar').count(),0);assert.equal(await by(page,'u2-coded-banner').count(),0);assert.equal(await page.locator('.coded-banner').count(),1);});
add('s34-import-errors','UI.md §3.4; m5-wording §9/§11','Choose mock zip in Library input; service rejects with two structured issues; expand Details.',[id('u2-import-errors'),id('u2-import-copy'),id('u2-import-close')],async page=>{await by(page,'u2-library').getByTestId('u2-import-zip').setInputFiles({name:'InvalidGraphic.zip',mimeType:'application/zip',buffer:Buffer.from('explicit mock zip; service returns structured issues')});await by(page,'u2-import-errors').waitFor();await open(page,'u2-import-details');});
add('s34-import-warning','UI.md §3.4','Mock imported Library row carries a yellow No thumbnail warning; scroll the actual row into its pane.',[id('u2-library-select-designed'),id('u2-library')+' .warnings'],async page=>{assert.match(await by(page,'u2-library').textContent(),/No thumbnail/);await page.locator(id('u2-library')+' > ul > li').first().scrollIntoViewIfNeeded();});
add('s34-export-pass','UI.md §3.4','Toolbar Export calls mock exportPrepare with all four checklist results passing.',[id('u2-export-dialog'),id('u2-export-download')],async page=>{await exportDialog(page);assert.equal(await by(page,'u2-export-download').isEnabled(),true);});
add('s34-export-font','UI.md §3.4','Mock exportPrepare returns an embedding warning and no artifact.',[id('u2-export-dialog'),id('u2-export-anyway')],async page=>{await exportDialog(page);assert.equal(await by(page,'u2-export-download').isDisabled(),true);});
add('s34-export-before','UI.md §3.4; review B2','Change the file name after preparation; the dialog now requires Export again before Save.',[id('u2-export-dialog'),id('u2-export-prepare')],async page=>{await exportDialog(page);await by(page,'u2-export-name').fill('Review lower third');await by(page,'u2-export-prepare').waitFor({state:'visible'});});
add('s34-export-accepted','UI.md §3.4; m5-wording §12 R2','Accept a mock font warning with Export anyway; retain the amber Fallback font row and original reason while Save zip stays primary and requires a fresh click.',[id('u2-export-dialog'),id('u2-export-download'),id('u2-check-fontEmbedding'),id('u2-export-dialog')+' p.warning'],async page=>{await exportDialog(page);const reason=await by(page,'u2-export-dialog').locator('p.warning').textContent();await click(page,'u2-export-anyway');await by(page,'u2-export-download').waitFor({state:'visible'});assert.equal(await by(page,'u2-export-download').textContent(),'Save zip…');assert.equal(await by(page,'u2-check-fontEmbedding').textContent(),'▲ Font embedding · Fallback font');assert.equal(await by(page,'u2-export-dialog').locator('p.warning').textContent(),reason);assert.equal(await by(page,'u2-export-download').evaluate(el=>el.classList.contains('primary')),true);});
add('s34-updated','UI.md §3.4','Library mock publication row reports usedInRundownItems=3; scroll the real usage note into its pane.',[id('u2-library')+' > ul > li .usage'],async page=>{assert.match(await by(page,'u2-library').textContent(),/Updated: used in 3 rundown items/);await page.locator(id('u2-library')+' > ul > li .usage').scrollIntoViewIfNeeded();});
for(const phase of ['choosing','saving'])add(`s10-native-${phase}`,'m5-wording §10; UI.md §3.4',`Real native service with mock Tauri IPC held in ${phase==='choosing'?'folder selection':'write phase'}; visible, politely announced caption inside the actual Export dialog; no OS dialog or write.`,[id('u2-export-dialog'),id('u2-export-cancel'),id('u2-export-download'),id('u2-transfer-status')],async page=>{
 await nativeStart(page);const status=by(page,'u2-export-dialog').getByTestId('u2-transfer-status');await status.waitFor({state:'visible'});
 assert.equal(await status.textContent(),phase==='saving'?'Saving…':'Waiting for you to choose a folder…');
 assert.equal(await status.getAttribute('role'),'status');assert.equal(await status.getAttribute('aria-live'),'polite');
 assert.equal(await page.getByTestId('u2-transfer-status').count(),1);assert.equal(await by(page,'u2-export-cancel').isDisabled(),true);
});
add('s10-native-error','m5-wording §10','Mock export IPC rejects with write; real adapter renders nativeWrite.',[id('u2-export-dialog'),id('u2-export-dialog')+' [role="alert"]'],async page=>{await nativeStart(page);await by(page,'u2-export-dialog').getByRole('alert').waitFor();assert.match(await by(page,'u2-export-dialog').getByRole('alert').textContent(),/couldn't be saved/);});
add('s10-native-platforms','m5-wording §13 T1','Mock desktop detection and Linux platform; folder disabled with nativeFolderPlatforms.',[id('u2-export-dialog'),id('u2-export-folder')],async page=>{await exportDialog(page);assert.equal(await by(page,'u2-export-folder').isDisabled(),true);assert.match(await by(page,'u2-export-dialog').textContent(),/available on macOS and Windows/);assert.doesNotMatch(await by(page,'u2-export-dialog').textContent(),/available on macOS only/);});
for(const outcome of ['cancelled','dismissed'])add(`s10-native-${outcome}`,'m5-wording §13 T2',`Windows platform mock and ${outcome} IPC result; real mounted export returns idle/no alert. Not native Esc or an OS dialog.`,[id('u2-export-dialog'),id('u2-export-download')],async page=>{await nativeStart(page);await page.waitForFunction(()=>!document.querySelector('[data-testid="u2-export-download"]').disabled);assert.equal(await by(page,'u2-export-dialog').getByRole('alert').count(),0);assert.equal(await by(page,'u2-export-dialog').getByRole('status').count(),0);});
add('s10-native-needed','m5-wording §12 R3 (supersedes §10 N4 header hint)','No Tauri service; revealDesktopOnly now sits under disabled Show file location, with nativeNeeded as its tooltip. No truncated Library header hint.',[id('u2-library-reveal-designed'),id('u2-library-reveal-caption-designed')],async page=>{await click(page,'u2-library-menu-designed');await view(page,'u2-library-reveal-caption-designed');assert.equal(await by(page,'u2-library').locator('.native-hint').count(),0);assert.equal(await by(page,'u2-library-reveal-designed').getAttribute('title'),'Only available in the noPlayout desktop app.');});
add('s10-native-reveal-error','m5-wording §10','Library Reveal calls mock location lookup, then mock IPC rejects revealTimeout.',[id('u2-native-reveal-error')],async page=>{await click(page,'u2-library-menu-designed');await click(page,'u2-library-reveal-designed');await by(page,'u2-native-reveal-error').waitFor();});
add('s11-save-issues','m5-wording §11','Toolbar Save is refused by mock documentSave with thumbnailUnavailable; store tags Save source.',[id('u2-import-errors')],async page=>{await click(page,'edit-save');await by(page,'u2-import-errors').waitFor();assert.equal(await by(page,'u2-import-errors').getAttribute('aria-label'),"Couldn't save this graphic");});
add('s11-preview-issues','m5-wording §11','Mock previewLoad rejects assetMissing; actual preview fail funnel tags source.',[id('u2-import-errors')],async page=>{assert.equal(await by(page,'u2-import-errors').getAttribute('aria-label'),"Couldn't preview this graphic");});
add('s35-starting','UI.md §3.5','Mock previewStart stays pending; real canvas starting state.',[id('preview-state'),id('canvas-caption')]);
add('s35-didnt-start','UI.md §3.5; review N6/N8','Mock previewStart refusal: glyph, retry and Health without the redundant generic banner.',[id('preview-state'),id('preview-retry'),id('canvas-caption')],async page=>{assert.equal(await by(page,'editor-error').count(),0);assert.equal(await by(page,'preview-state').locator('.error-glyph').count(),1);});
add('s35-running','UI.md §3.5','Mock running status plus identity-checked mock JPEG through previewFrames; no live CEF.',[id('canvas-caption'),id('canvas-handle-0')]);
add('s35-stopped-protect','UI.md §3.5; m5-wording §11','Mock preview refusal overBudget; real preview issues dialog says Preview stopped to protect playout.',[id('u2-import-errors')],async page=>{assert.match(await by(page,'u2-import-errors').textContent(),/Preview stopped to protect playout/);});
add('s36-link-warn','UI.md §3.6','Mock open-show link report; rename field id, Apply, then Save to open the real link-break confirmation.',[id('u2-link-save-dialog')],async page=>{await fieldAdvanced(page,'headline');await by(page,'u2-field-id').fill('headlineChanged');await by(page,'u2-link-inline-id').waitFor();await click(page,'u2-field-apply');await by(page,'u2-link-tag-headlineChanged').waitFor();await view(page,'u2-link-tag-headlineChanged');await click(page,'edit-save');await by(page,'u2-link-save-dialog').waitFor();},{coverage:[['linked-field tag alongside the confirmation',id('u2-link-tag-headlineChanged')]]});
add('s36-link-tag','UI.md §3.6 (tag companion)','Scroll Data fields to its actual ⇄ Home score tag, before any break.',[id('u2-link-tag-headline')],async page=>{await by(page,'u2-link-tag-headline').waitFor();await view(page,'u2-link-tag-headline');});
add('s36-link-inline','UI.md §3.6 (inline companion)','Type a different field id in Advanced; real link report shows the inline warning before Apply.',[id('u2-field-id'),id('u2-link-inline-id')],async page=>{await fieldAdvanced(page,'headline');await by(page,'u2-field-id').fill('headlineChanged');await by(page,'u2-link-inline-id').waitFor();await center(page,'fields-region',['u2-field-id','u2-link-inline-id']);});
add('f-fonts-empty','m5-wording §8 F1','No graphic/no fonts; Library Fonts starts open.',[id('library-fonts')]);
add('f-fonts-with-fonts','m5-wording §8 F1','Import a mock OTF with explicit licence tick; Fonts remains open with family/weight row.',[id('library-fonts')],async page=>{await fontOpen(page);await by(page,'import-font-file').setInputFiles(fontFile);await by(page,'import-font-permission').check();await click(page,'import-font-confirm');await by(page,'import-font-dialog').waitFor({state:'detached'});assert.match(await by(page,'library-fonts').textContent(),/Example Sans · 700/);assert.equal(await page.evaluate(()=>window.__editScreens.snapshot().calls.find(call=>call.method==='fontUpload').redistributionConfirmed),true);});
add('f-font-refusal','m5-wording §8 F2','Empty Designed graphic; press + Text with no allowed font.',[id('refusal-import-font'),id('editor-error')],async page=>{await click(page,'add-text');await by(page,'refusal-import-font').waitFor();});
add('f-import-font-open','m5-wording §8 F4','Library Import font opens the shared dialog; no file and tick false.',[id('import-font-dialog')],async page=>{await fontOpen(page);assert.equal(await by(page,'import-font-permission').isChecked(),false);assert.equal(await by(page,'import-font-confirm').isDisabled(),true);});
add('f-import-font-ready','m5-wording §8 F4','Pick mock OTF and tick explicit redistribution permission; Import enabled.',[id('import-font-dialog')],async page=>{await fontOpen(page);await by(page,'import-font-file').setInputFiles(fontFile);await by(page,'import-font-permission').check();assert.equal(await by(page,'import-font-confirm').isEnabled(),true);});

const filter=new Set(process.argv.slice(3));const selected=scenarios.filter(s=>!filter.size||filter.has(s.state));assert.ok(selected.length,'Unknown state filter');
const thumb=await fs.readFile(path.join(repo,'fixtures/designed/contract-example/assets/9f2d716007711a324942a2702010d33b6c986b3c6614deb09963b99476e8e7e3.png'));
const fixtureUrl=`/@fs/${path.join(here,'edit-screens-fixture.svelte')}`;
const html=`<!doctype html><html><head><meta charset="utf-8"><title>Edit screen review · mock canvas</title></head><body><div id="review"></div><script type="module">import {mount} from 'svelte';import Fixture from '${fixtureUrl}';mount(Fixture,{target:document.getElementById('review')});</script></body></html>`;
const virtualCore='\0edit-screens-core',virtualEvent='\0edit-screens-event';
const server=await createServer({configFile:path.join(web,'vite.config.ts'),server:{port:0,fs:{allow:[repo]}},plugins:[{
 name:'edit-screens-mocks',enforce:'pre',
 resolveId(source){if(source==='@tauri-apps/api/core')return virtualCore;if(source==='@tauri-apps/api/event')return virtualEvent;},
 load(module){if(module===virtualCore)return 'export const invoke=(...args)=>window.__editScreensBridge.invoke(...args);';if(module===virtualEvent)return 'export const listen=(...args)=>window.__editScreensBridge.listen(...args);';},
 configureServer(s){s.middlewares.use(async(req,res,next)=>{if(req.url?.startsWith('/edit-screens-review')){res.setHeader('Content-Type','text/html');res.end(await s.transformIndexHtml('/edit-screens-review',html));}else if(req.url==='/api/v1/edit-screens-thumbnail'){res.setHeader('Content-Type','image/png');res.end(thumb);}else next();});},
}]});
const screens=[],gaps=[],errors=[];let browser,version='';
async function bounds(locator){
 if(await locator.count()!==1)return {ok:false,reason:`expected one control, found ${await locator.count()}`};
 return locator.evaluate(el=>{
  const r=el.getBoundingClientRect();const box={x:r.x,y:r.y,width:r.width,height:r.height};
  if(!r.width||!r.height||getComputedStyle(el).visibility==='hidden')return{ok:false,reason:'not rendered/visible',box};
  if(r.left<0||r.top<0||r.right>innerWidth+0.5||r.bottom>innerHeight+0.5)return{ok:false,reason:'outside viewport',box};
  // A viewport-fixed scrim escapes the ordinary scroll clipping of its DOM ancestors.
  // Still check the dialog's own overflow before stopping at that fixed scrim.
  for(let parent=el.parentElement;parent;parent=parent.parentElement){const style=getComputedStyle(parent),p=parent.getBoundingClientRect();if(/auto|hidden|scroll|clip/.test(style.overflowY)&&(r.top<p.top-1||r.bottom>p.bottom+1)||/auto|hidden|scroll|clip/.test(style.overflowX)&&(r.left<p.left-1||r.right>p.right+1))return{ok:false,reason:'clipped by real '+(parent.getAttribute('data-testid')||parent.className||parent.tagName),box};if(style.position==='fixed')break;}
  return{ok:true,box};
 });
}
async function popupDifference(page,bytes){
 const before=popupBaselines.get(page);assert.ok(before,'Missing closed-popup baseline');
 const box=await by(page,'u2-key-easing').boundingBox();assert.ok(box);
 return page.evaluate(async({before,after,box})=>{
  const decode=async data=>{const blob=await fetch('data:image/png;base64,'+data).then(r=>r.blob()),image=await createImageBitmap(blob);const canvas=document.createElement('canvas');canvas.width=image.width;canvas.height=image.height;const context=canvas.getContext('2d');context.drawImage(image,0,0);image.close();return{pixels:context.getImageData(0,0,canvas.width,canvas.height).data,width:canvas.width};};
  const a=await decode(before),b=await decode(after);let changed=0;
  for(let i=0;i<a.pixels.length;i+=4){const x=i/4%a.width,y=Math.floor(i/4/a.width);if(x>=box.x-8&&x<=box.x+box.width+8&&y>=box.y-8&&y<=box.y+box.height+8)continue;if(Math.max(...[0,1,2].map(n=>Math.abs(a.pixels[i+n]-b.pixels[i+n])))>2)changed++;}
  return {changedPixelsOutsideSelect:changed,selectStillOpen:document.querySelector('[data-testid="u2-key-easing"]').matches(':open')};
 },{before:before.toString('base64'),after:bytes.toString('base64'),box});
}
await fs.mkdir(out,{recursive:true});
try{
 await server.listen();const base=server.resolvedUrls.local[0];browser=await chromium.launch({headless:true});version=browser.version();
 for(const size of [{width:1280,height:800},{width:1920,height:1080}]){
  const page=await browser.newPage({viewport:size,deviceScaleFactor:1});page.setDefaultTimeout(7000);
  page.on('pageerror',error=>errors.push({state:new URL(page.url()).searchParams.get('state'),...size,error:error.message}));
  await page.addInitScript(()=>{
   const state=new URLSearchParams(location.search).get('state')??'';
   if(state.startsWith('s10-native-')&&state!=='s10-native-needed'){
    Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{},configurable:true});
    Object.defineProperty(navigator,'platform',{get:()=>state==='s10-native-platforms'?'Linux x86_64':['s10-native-cancelled','s10-native-dismissed'].includes(state)?'Win32':'MacIntel',configurable:true});
   }
  });
  for(const scenario of selected){
   try{
    await page.goto(new URL(`edit-screens-review?state=${scenario.state}`,base).href);await by(page,'edit-workspace').waitFor();await page.evaluate(()=>document.fonts.ready);
    if(scenario.state==='s35-starting')await by(page,'preview-state').waitFor();
    else if(scenario.state==='s35-didnt-start')await by(page,'preview-retry').waitFor();
    else if(['s11-preview-issues','s35-stopped-protect'].includes(scenario.state))await by(page,'u2-import-errors').waitFor();
    else if(!scenario.state.startsWith('f-')||scenario.state==='f-font-refusal')await page.waitForFunction(()=>window.__editScreens.snapshot().hasFrame);
    await scenario.prepare(page);
    if(!scenario.popup)await page.evaluate(async()=>{await document.fonts.ready;await Promise.all([...document.images].filter(image=>image.getBoundingClientRect().width>0).map(image=>image.decode()));});
    const checks=[],extraControls=[];let reviewLayout;
    if(scenario.state==='s31-designed')extraControls.push(...(size.width>=1800?[id('u2-track-element'),id('u2-track-property'),id('u2-track-add')]:[id('u2-track-toggle')]));
    if(scenario.state.startsWith('s32-field')||scenario.state==='s31-designed-fields'){
     const heading=page.locator(id('u2-data-fields')+' > h2');extraControls.push(id('u2-data-fields')+' > h2');
     reviewLayout=await heading.evaluate(el=>{const pane=el.closest('[data-testid="fields-region"]'),h=el.getBoundingClientRect(),p=pane.getBoundingClientRect(),style=getComputedStyle(el);return{headingTop:h.top,paneTop:p.top,headingBottom:h.bottom,paneBottom:p.bottom,position:style.position,opaqueSurface:style.backgroundColor===getComputedStyle(el.parentElement).backgroundColor,scrollTop:pane.scrollTop};});
     assert.equal(reviewLayout.position,'sticky');assert.equal(reviewLayout.opaqueSurface,true);assert.ok(reviewLayout.headingTop>=reviewLayout.paneTop&&reviewLayout.headingBottom<=reviewLayout.paneBottom,'Data fields heading must remain visible while its region scrolls');
    }
    for(const selector of new Set([id('mode-edit'),...scenario.controls,...extraControls]))checks.push({selector,...await bounds(page.locator(selector))});
    assert.deepEqual(checks.filter(check=>!check.ok),[],'Named control bounds/clipping checks failed');
    const partial=[];
    for(const [requirement,selector]of scenario.coverage??[]){const measured=await bounds(page.locator(selector));if(!measured.ok)partial.push(`${requirement} is not co-visible in the real default layout (${measured.reason}); see scroll companions.`);}

    const filename=`${scenario.state}-${size.width}x${size.height}.png`,destination=path.join(out,filename);
    await page.screenshot({path:destination,animations:'disabled'});const bytes=await fs.readFile(destination);assert.equal(bytes.subarray(0,8).toString('hex'),'89504e470d0a1a0a');assert.equal(bytes.readUInt32BE(16),size.width);assert.equal(bytes.readUInt32BE(20),size.height);
    const popup=scenario.popup?await popupDifference(page,bytes):undefined;
    if(popup&&popup.changedPixelsOutsideSelect<100)partial.push(`Chromium reports the actual native select open, but its popup is absent from the screenshot (${popup.changedPixelsOutsideSelect} changed pixels outside the select). No replacement menu was fabricated.`);
    screens.push({filename,state:scenario.state,section:scenario.section,head,worktreeDirty:dirty,...size,how:scenario.how,checks,partial,popup,reviewLayout,mockCalls:await page.evaluate(()=>window.__editScreens.snapshot().calls),sha256:createHash('sha256').update(bytes).digest('hex')});
    for(const reason of partial)gaps.push({state:scenario.state,...size,kind:'partial',reason});
    console.log(`Captured ${filename}${partial.length?' (partial coverage recorded)':''}`);
   }catch(error){gaps.push({state:scenario.state,...size,kind:'unreachable',reason:String(error)+(error.actual?JSON.stringify(error.actual):'')});console.error(`GAP ${scenario.state} ${size.width}x${size.height}:`,error);}
   await page.keyboard.press('Escape').catch(()=>{});
  }
  await page.close();
 }
 assert.deepEqual(errors,[],'Browser page errors must be zero');
 assert.equal(gaps.filter(g=>g.kind==='unreachable').length,0,'Unexpected unreachable state/control; fix the harness or document a genuine product gap explicitly');
 assert.equal(screens.length,selected.length*2,'Every listed state needs both viewports');
}finally{
 await browser?.close();await server.close();
 const manifest={head,worktreeDirty:dirty,browser:version,requestedStates:selected.map(s=>s.state),pngCount:screens.length,screens,gaps,pageErrors:errors,evidence:'Real Edit/TopBar and controls with mock services/IPC. Canvas is an explicitly labelled mock JPEG, NOT a live CEF frame. No native OS dialogs, export writes, renderer, NDI or M2 run.',};
 await fs.writeFile(path.join(out,'manifest.json'),JSON.stringify(manifest,null,2)+'\n');
 const escape=text=>text.replaceAll('|','\\|').replaceAll('\n',' ');
 const rows=screens.map(s=>`| [${s.filename}](${s.filename}) | ${s.section} | ${s.head} | ${escape(s.how)}${s.partial.length?' Partial: '+escape(s.partial.join(' ')):''} |`);
 const gapRows=gaps.map(g=>`- ${g.state} ${g.width}×${g.height} (${g.kind}): ${g.reason}`);
 await fs.writeFile(path.join(out,'INDEX.md'),[
  '# Edit screen review',
  `Head: ${head}. Worktree dirty at capture: ${dirty}. Chromium ${version}.`,
  `${screens.length} PNGs; ${selected.length} requested states, two viewport runs (1280×800 and 1920×1080). Page errors: ${errors.length}.`,
  'The canvas frame is a labelled MOCK IMAGE, not a live CEF frame. The live canvas is covered by the M2 run, not these screenshots. All data, engine responses, preview transport and native IPC here are mocks; there are no real OS dialogs or writes. The harness uses the actual Edit/TopBar/panels and product CSS from the recorded head, without CSS overrides or replacement DOM. Browser scrolling is recorded rather than resizing product panels to fit.',
  'Number min/max and Choice controls are mutually exclusive in the actual field editor, so a choice-field companion is included. Native popups are opened by actual Chromium select interaction (no DOM replacement). Each PNG has SHA-256, viewport and named-control/clipping checks in manifest.json.',
  `| PNG | UI/wording section | Head SHA | How produced (mock data) |\n|---|---|---|---|\n${rows.join('\n')}`,
  '## Gaps and partial coverage',gapRows.length?gapRows.join('\n'):'None.',
  '## Not exercised',
  'Live CEF/NDI, pixel parity, native file/folder sheets or Reveal, actual font decoding, export disk writes, 8 GB M2/noComms load and Usopp visual approval.',
 ].join('\n\n')+'\n');
 const recheck=screens.filter(s=>['s31-designed-','s34-export-','s10-native-','s32-library-menu-','s32-field-advanced-'].some(prefix=>s.filename.startsWith(prefix)));
 await fs.appendFile(path.join(out,'INDEX.md'),`\n## Usopp r5 recheck set\n\nRecheck all s31-designed-*, s34-export-*, s10-native-*, s32-library-menu-* and s32-field-advanced-* at both viewports. The separate s31-designed-keyframes companion is retired: the main s31-designed view now asserts the first two tracks and every keyframe are visible without scrolling, with exact ruler/lane origins and widths.\n\n${recheck.map(s=>`- [${s.filename}](${s.filename})`).join('\n')}\n`);
}
console.log(`RESULT ${screens.length} PNGs; ${selected.length} states; ${errors.length} page errors; ${gaps.filter(g=>g.kind==='unreachable').length} unreachable viewport/state pairs; ${gaps.filter(g=>g.kind==='partial').length} partial-coverage notes.`);
if(errors.length)process.exitCode=1;

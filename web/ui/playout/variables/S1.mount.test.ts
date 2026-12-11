// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { configureApi, resetApi } from '../../lib/api.ts';
import { resetStore, store } from '../../lib/store.svelte.ts';
import { variables } from '../../lib/variables.svelte.ts';
import { DEFAULT_BINDINGS, install, isFieldElement } from '../../lib/hotkeys.ts';
import { dispatchKey } from '../../shell/keys.ts';
import { modalOpen, resetUi, ui, closeDialog } from '../../lib/ui.svelte.ts';
import { manifests, forget } from '../data/manifests.svelte.ts';
import type { ItemLink, OgrafManifest, RundownItem, VariableView } from '../../lib/types.ts';
import * as wire from '../../lib/__fixtures__/engine-wire.ts';
import VariablesPanel from './VariablesPanel.svelte';
import DataPanel from '../data/DataPanel.svelte';
import Rundown from '../rundown/Rundown.svelte';
import DataSources from '../../datasources/DataSources.svelte';
import VariableDialog from '../../datasources/VariableDialog.svelte';
import { apiAddress } from '../../settings/remote.ts';
import Remote from '../../settings/Remote.svelte';
import Settings from '../../settings/Settings.svelte';
import { deleteUndoToast } from '../data/link/notices.svelte.ts';
import { readPreference, writePreference } from '../../lib/local-prefs.ts';
import { fieldKind, formatsFor } from '../../lib/variable-format.ts';
import { undoUnlink } from '../data/link/model.ts';
import { noticeSelection, deletedNotices } from '../data/link/notices.svelte.ts';
import { pinnedFor } from '../strip/strip.ts';
const score: VariableView = { ...wire.variableCreate, name: 'Home score', min: 0, value: 44, display: '44' };
const clock: VariableView = { ...wire.variableStart, running: false, name: 'Game clock', display: '7:43', valueMs: 463000, tenthsUnderMinute: true };
const manifest: OgrafManifest = { id: 'g', name: 'Scorebug', schema: { type: 'object', properties: {
  score: { type: 'integer', title: 'Home score', minimum: 0, maximum: 999 }, text: { type: 'string', title: 'Text' },
  hidden: { type: 'string', title: 'Game clock', hidden: true }, choice: { type: 'string', title: 'Possession', enum: ['home','away'], gddOptions: { labels: { home: 'Home', away: 'Away' } } }, yes: { type: 'boolean', title: 'Show fouls' }, nested: { type: 'object', properties: { name: { type: 'string' } } }, array: { type: 'array', items: { type: 'string' } },
} }, customActions: [{ id: 'start', name: 'Start clock' }, { id: 'stop', name: 'Stop clock' }] };
let component: ReturnType<typeof mount> | null = null, stopKeys: () => void;
let requests: { path: string; method: string; body: any }[] = [];
let refuse = false;
function seed(items: VariableView[] = [score, clock]) {
  variables.frame({ epoch: 'test', rev: 1, kind: 'variables', payload: { variables: items, serverNow: { utcUs: (performance.timeOrigin + performance.now()) * 1000, mono: { run: 'test', us: 0 } } } });
  const item: RundownItem = { id: 'item', takeId: 10, name: 'Scorebug', groupId: null, graphic: { id: 'g', versionHash: 'h' }, data: { score: 44, text: 'typed', hidden: '7:43', choice: 'home', yes: true }, target: { channelId: '1', layer: 1 }, liveUpdate: true, mappings: [], pinnedActions: ['start'], links: {}, hiddenActions: [] };
  store.engine.origin = 'http://localhost';
  store.document = { ...wire.document, items: [item] };
  store.documentRevision = 1;
  store.playout = { ...wire.snapshot, selected: item.id, show: { ...wire.snapshot.show, id: store.document.id, revision: 1 }, tally: [{ itemId: item.id, takeId: 10, name: item.name, onAir: [{ channel: '1', layer: 1 }], cued: ['1'] }] };
  forget(); manifests.g = { state: 'ready', manifest };
}
function item() { return store.document!.items[0]!; }
function link(key = 'score', v = score, format: ItemLink['format'] = 'identity') { item().links[key] = { variableId: v.id, format }; }
function button(text: string, root: ParentNode = document): HTMLButtonElement { const b = [...root.querySelectorAll('button')].find(b => b.textContent?.trim() === text); expect(b, text).toBeTruthy(); return b!; }
function click(text: string, root?: ParentNode) { button(text, root).click(); flushSync(); }
function field(key: string) { return document.querySelector<HTMLInputElement>(`[data-testid="field-${key}"] input, [data-testid="field-${key}"] select`)!; }
function type(input: HTMLInputElement, text: string) { input.focus(); input.value = text; input.dispatchEvent(new Event('input', { bubbles: true })); flushSync(); }
function labelled(name: string) { return [...document.querySelectorAll('label')].find(l => [...l.childNodes].filter(n=>n.nodeType===Node.TEXT_NODE).map(n=>n.textContent).join('').trim() === name)!.querySelector<HTMLInputElement>('input,select')!; }
function key(code: string, ctrlKey = false) { document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key: code === 'Space' ? ' ' : code, code, ctrlKey, bubbles: true, cancelable: true })); flushSync(); }
async function settle() { for (let i = 0; i < 8; i++) { await Promise.resolve(); flushSync(); } }
function show(C: any, props: any = {}) { component = mount(C, { target: document.body, props }); flushSync(); }
beforeEach(() => {
  resetStore(); resetUi(); resetApi(); localStorage.clear(); document.body.innerHTML = ''; requests = []; refuse = false;
  Object.keys(deletedNotices).forEach(k => delete deletedNotices[k]); noticeSelection(null);
  Object.defineProperty(window, 'innerWidth', { value: 1920, configurable: true });
  configureApi({ origin: () => 'http://localhost', fetch: async (url, init) => {
    const path = new URL(String(url)).pathname, body = init?.body ? JSON.parse(String(init.body)) : null, method = init?.method ?? 'GET';
    requests.push({ path, body, method });
    if (refuse) return new Response(JSON.stringify(wire.variable422), { status: 422, headers: { 'content-type': 'application/problem+json' } });
    let reply: unknown = score;
    if (path.endsWith('/library/g')) reply = { manifest };
    if (path.includes('/links/') || path.endsWith('/hidden-actions')) {
      const next = JSON.parse(JSON.stringify(item())) as RundownItem;
      if (path.endsWith('/hidden-actions')) next.hiddenActions = body.actionIds;
      else {
        const k = decodeURIComponent(path.split('/').at(-1)!);
        if (method === 'DELETE') delete next.links[k];
        else { const v = variables.byId.get(body.variableId)!; const props = manifest.schema!.properties as Record<string, Record<string,unknown>>; next.links[k] = { ...body, format: body.format ?? formatsFor(v.type,fieldKind(props[k]!)!)[0]! }; }
      }
      reply = { revision: (store.documentRevision ?? 0) + 1, kind: 'edit', affectedItems: [next.id], items: [next], removedItems: [], insertedItems: [], orderChanged: false };
    }
    if (path === '/api/v1/variables' && method === 'POST') {
      const value = body.value ?? body.start;
      const created = { ...score, ...body, id: body.id ?? `created-${body.name}`, value, display: String(value), ...(body.type === 'clock' ? {valueMs:body.resetValuesMs[0],running:false,anchorServerUs:null,follows:body.follows ?? null} : {}) } as VariableView;
      variables.frame({epoch:'test',rev:100,kind:'variableChanged',payload:{variable:created}}); reply=created;
    }
    if (method === 'DELETE' && path.includes('/variables/')) reply = { id: score.id, unlinked: [{ itemId: 'item', fieldKey: 'score' }] };
    return new Response(JSON.stringify(reply), { headers: { 'content-type': 'application/json' } });
  } });
  stopKeys = install(window, { context: () => ({ screen: 'playout', dialogOpen: modalOpen(), fieldFocused: isFieldElement(document.activeElement) }), bindings: DEFAULT_BINDINGS, layout: 'standard', onKey: (r,e) => dispatchKey(r,e,{ actions: { key: () => requests.push({ path: 'TAKE', method: '', body: null }) }, topDialog: () => ui.dialogs[0] ?? null, closeDialog: (id,button) => closeDialog(id,{button}), blurActive: () => (document.activeElement as HTMLElement)?.blur() }) });
});
afterEach(async () => { stopKeys(); if (component) await unmount(component); component = null; resetUi(); resetStore(); });
it('limits disable crossing steps and name the lowest/highest in the hover line', () => {
  seed([{ ...score, value: 0, display: '0' }]); show(VariablesPanel);
  expect(button('−1').disabled).toBe(true); expect(button('−1').parentElement?.title).toBe('Home score is at its lowest (0)');
  variables.frame({ epoch: 'test', rev: 2, kind: 'variableChanged', payload: { variable: { ...score, value: 998, display: '998' } } }); flushSync();
  expect(button('+2').disabled).toBe(true); expect(button('+1').disabled).toBe(false);
});
it('double Start sends two starts, never a stop; event alone changes the clock pill', async () => {
  seed([clock]); show(VariablesPanel); click('▶ Start'); click('▶ Start'); await settle();
  expect(requests.map(r => r.path)).toEqual(['/api/v1/variables/game/start', '/api/v1/variables/game/start']);
  expect(document.querySelector('.pill')?.textContent).toContain('❚❚');
  variables.frame({ epoch: 'test', rev: 2, kind: 'variableChanged', payload: { variable: { ...clock, running: true } } }); flushSync();
  expect(document.querySelector('.pill')?.textContent).toContain('▶');
});
it('panel absent without In Playout; collapse rail remembers and narrow defaults; never moves selection', async () => {
  seed([{ ...score, inPlayout: false }]); show(VariablesPanel); expect(document.querySelector('[data-testid=variables-panel]')).toBeNull();
  variables.frame({ epoch: 'test', rev: 2, kind: 'variables', payload: { variables: [score] } }); flushSync();
  click('▸'); expect(localStorage.getItem('noplayout.s1.variables-collapsed')).toBe('true'); expect(document.querySelector('[data-testid=variables-rail]')?.textContent).toContain('Variables · 1');
  expect(store.playout?.selected).toBe('item');
  await unmount(component!); component = null; localStorage.clear(); Object.defineProperty(window, 'innerWidth', { value: 1439 }); show(VariablesPanel); expect(document.querySelector('[data-testid=variables-rail]')).not.toBeNull();
});
it('click-to-type limits, quick values, yes/no and Set popover pause Space', async () => {
  seed([score, { ...wire.variables.variables[1]!, quickValues: ['1ST','2ND'] } as VariableView, wire.variables.variables[2]!, clock]); show(VariablesPanel);
  click('44'); await settle(); const input = document.querySelector<HTMLInputElement>('input[aria-label="Home score"]')!; type(input, '1044'); key('Space'); key('Enter'); await settle();
  expect(document.body.textContent).toContain('● Highest is 999'); expect(requests).toEqual([]);
  click('2ND'); const sw = document.querySelector<HTMLInputElement>('[role=switch]')!; sw.click(); click('Set…'); await settle();
  document.querySelector<HTMLInputElement>('[role=dialog] input')!.focus(); key('Space'); expect(requests.some(r => r.path === 'TAKE')).toBe(false);
  expect(requests.filter(r => r.path.endsWith('/set')).map(r => r.body.value)).toEqual(['2ND', false]);
});
it('follower right-click Start/Stop, reset index and Set use the frozen clock clients without moving cue', async () => {
  const follower={...clock,id:'shot',remoteName:'shot',name:'Shot clock',follows:clock.id,resetValuesMs:[30000,20000]};
  seed([clock,follower]); show(VariablesPanel);
  const row=document.querySelector<HTMLElement>('[data-variable=shot]')!;
  expect(row.textContent).toContain('runs with Game clock'); expect(row.textContent).not.toContain('▶ Start');
  row.dispatchEvent(new MouseEvent('contextmenu',{bubbles:true,cancelable:true})); flushSync(); click('▶ Start',row); await settle();
  row.dispatchEvent(new MouseEvent('contextmenu',{bubbles:true,cancelable:true})); flushSync(); click('❚❚ Stop',row); await settle();
  click('↺ 20',row); await settle(); click('Set…',row); await settle(); type(row.querySelector<HTMLInputElement>('[role=dialog] input')!,'12.3'); key('Enter'); await settle();
  expect(requests.map(r=>[r.path,r.body])).toEqual([['/api/v1/variables/shot/start',null],['/api/v1/variables/shot/stop',null],['/api/v1/variables/shot/reset',{to:1}],['/api/v1/variables/shot/set',{value:'12.3'}]]);
  expect(store.playout?.selected).toBe('item');
});
it('field create derives limits/current value then links that exact field; nested and array have no link', async () => {
  seed(); show(DataPanel); expect(document.querySelector('[data-testid=field-name]')?.parentElement?.querySelector('.link')).toBeFalsy();
  document.querySelector<HTMLButtonElement>('[aria-label="Home score · ⇄ Link…"]')!.click(); flushSync(); await settle(); key('Space');
  click('＋ New show variable “Home score”'); await settle();
  expect(requests.filter(r => r.method === 'POST' || r.method === 'PUT')).toEqual([
    { path: '/api/v1/variables', method: 'POST', body: { name: 'Home score', type: 'number', start: 44, min: 0, max: 999, steps: [-1,1,2,3] } },
    { path: '/api/v1/rundown/items/item/links/score', method: 'PUT', body: { variableId: 'created-Home score' } },
  ]);
});
it.each([
  ['identity', 'number', 'score', '46', 46], ['as-is', 'number', 'text', ' 46 ', '46'], ['upper-case', 'number', 'text', ' 46 ', '46'], ['ordinal', 'number', 'text', '21st', 21],
  ['identity', 'text', 'text', ' raw ', ' raw '], ['upper-case', 'text', 'text', 'Mixed case', 'Mixed case'], ['mss', 'clock', 'text', '7:43', '7:43'],
] as const)('linked %s %s typing sends set only', async (format,typeName,k,input,expected) => {
  const v = typeName === 'clock' ? clock : typeName === 'text' ? wire.variables.variables[1]! : score;
  seed([v]); link(k,v,format); show(DataPanel); type(field(k),input); key('Space'); key('Enter'); await settle();
  expect(requests.filter(r => r.method === 'POST')).toEqual([{ path: `/api/v1/variables/${v.remoteName}/set`, method: 'POST', body: { value: expected } }]);
  expect(requests.some(r => r.method === 'PATCH' || r.path === 'TAKE')).toBe(false);
});
it('ordinal invalid input sends nothing; linked 422 is inline and variable unchanged', async () => {
  seed(); link('text', score, 'ordinal'); show(DataPanel); type(field('text'),'nope'); key('Enter'); await settle(); expect(document.body.textContent).toContain('Type a whole number.'); expect(requests).toEqual([]);
  refuse = true; type(field('text'),'1000th'); key('Enter'); await settle(); expect(document.body.textContent).toContain('Highest is 999'); expect(variables.byId.get(score.id)).toEqual(score);
});
it('linked choice sends option value and yes/no sends a boolean', async () => {
  const text = wire.variables.variables[1]!, yes = wire.variables.variables[2]!; seed([text,yes]); link('choice',text,'match-choice'); link('yes',yes); show(DataPanel);
  const select = field('choice'); select.value = 'away'; select.dispatchEvent(new Event('change',{bubbles:true})); field('yes').click(); await settle();
  expect(requests.filter(r => r.method === 'POST').map(r => r.body)).toEqual([{ value:'away' },{ value:false }]);
});
it('yes/no variable inputs pause Space and their switch waits for the authoritative event', async () => {
  const yes = wire.variables.variables[2]!;
  seed([yes]); show(VariablesPanel);
  const sw = document.querySelector<HTMLInputElement>('[role=switch]')!;
  sw.focus(); key('Space'); expect(requests.some(r => r.path === 'TAKE')).toBe(false);
  sw.click(); await settle();
  expect(requests.at(-1)?.body).toEqual({value:false}); expect(sw.checked).toBe(true);
  variables.frame({epoch:'test',rev:2,kind:'variableChanged',payload:{variable:{...yes,value:false,display:'No'}}}); flushSync();
  expect(sw.checked).toBe(false);
});
it('unlink calls DELETE, keeps typed value and local Ctrl+Z inverse re-PUTs old link', async () => {
  seed(); link(); show(DataPanel); click('⇄ Home score ▾'); click('Unlink: keep 44 as typed'); await settle();
  expect(item().links.score).toBeUndefined(); expect(field('score').value).toBe('44'); expect(undoUnlink('item')).toBe(true); await settle(); expect(item().links.score).toEqual({ variableId:score.id,format:'identity' });
});
it('actual rundown Ctrl+Z dispatch re-links the selected item after Unlink', async () => {
  seed(); link(); show(DataPanel); click('⇄ Home score ▾'); click('Unlink: keep 44 as typed'); await settle();
  const list = mount(Rundown,{target:document.body,props:{rows:[],empty:false,selectedId:'item',onadd:()=>{},onimport:()=>{},onrenumber:()=>{},ontarget:()=>{}}}); flushSync();
  try { document.body.tabIndex=-1; document.body.focus(); key('KeyZ',true); await settle(); expect(item().links.score).toEqual({variableId:score.id,format:'identity'}); expect(requests.filter(r=>r.method==='PUT')).toHaveLength(1); }
  finally { await unmount(list); }
});
it('More fields remembers per item, links count includes hidden, picker and tag menu block Space', async () => {
  seed(); link('hidden',clock,'mss'); show(DataPanel); expect(field('hidden')).toBeNull(); click('▸ More fields · 1 · 1 linked'); expect(field('hidden').value).toBe('7:43'); expect(localStorage.getItem('noplayout.s1.more-fields.item')).toBe('true');
  click('⇄ Game clock · M:SS ▾');
  expect(modalOpen(), 'tag menu gates transport').toBe(true);
  document.body.focus(); key('Space'); expect(requests.some(r => r.path === 'TAKE')).toBe(false);
  click('Format ▸'); await settle();
  expect(document.querySelector('.picker'), 'format step mounted').not.toBeNull();
  expect(modalOpen(), 'format picker gates transport').toBe(true);
  key('Space'); expect(requests.some(r => r.path === 'TAKE')).toBe(false);
});
it('variableDeleted records one notice and toast listing every field; next selection clears notice', () => {
  seed(); link(); show(DataPanel);
  variables.frame({ epoch:'test',rev:2,kind:'variableDeleted',payload:{id:score.id,unlinked:[{itemId:'item',fieldKey:'score'},{itemId:'item',fieldKey:'text'}]} }); flushSync();
  expect(document.body.textContent).toContain('Was linked to Home score'); expect(ui.toasts).toHaveLength(1); expect(ui.toasts[0]?.text).toContain('10 Scorebug · Home score'); expect(ui.toasts[0]?.text).toContain('10 Scorebug · Text'); store.playout!.selected = null; flushSync(); store.playout!.selected = 'item'; flushSync(); expect(document.body.textContent).not.toContain('Was linked');
});
it('first-link info once, Choose none ticked, Hide n saved, hidden list and unhide; pin inactive not removed', async () => {
  seed(); link(); show(DataPanel); click('Choose…'); expect([...document.querySelectorAll<HTMLInputElement>('[data-custom-modal] input')].every(i => !i.checked)).toBe(true);
  document.querySelector<HTMLInputElement>('[data-custom-modal] input[value=start]')!.click(); flushSync(); click('Hide 1'); await settle();
  expect(requests.at(-1)?.body).toEqual({ actionIds:['start'] }); expect(item().pinnedActions).toEqual(['start']); expect(pinnedFor({itemId:'item'} as never,store.document,() => manifest)).toEqual([]);
  click('▸ 1 hidden actions · Start clock · click to show or unhide'); click('Unhide'); await settle(); expect(item().hiddenActions).toEqual([]);
  expect(document.querySelector('[data-testid=first-link-info]')).toBeNull();
});
it('Not now remembers dismissal on this computer', () => { seed(); link(); show(DataPanel); click('Not now'); expect(localStorage.getItem('noplayout.s1.first-link.item')).toBe('true'); expect(document.querySelector('[data-testid=first-link-info]')).toBeNull(); });
it.each(['number','text','yesNo','clock'] as const)('New %s type sends settings, no later controls', async typeName => {
  seed(); show(VariableDialog,{onclose:vi.fn()});
  const cards = document.querySelectorAll<HTMLButtonElement>('.types button'); cards[['number','text','yesNo','clock'].indexOf(typeName)]!.click(); flushSync();
  const input = document.querySelector<HTMLInputElement>('[data-custom-modal] input')!; type(input,'Example'); key('Space'); click('Create'); await settle();
  expect(requests.at(-1)?.body.type).toBe(typeName); expect(requests.some(r => r.path === 'TAKE')).toBe(false);
  expect(document.body.textContent).not.toMatch(/MANUAL|Back to live|Live from|Add data source|Scoreboard|as a number|value map|Remote name|drag handle/);
});
it('Data sources New opens Number settings, edits limits/steps/sub-label and In Playout', async () => {
  seed(); show(DataSources); click('＋ New variable'); await settle();
  type(labelled('Name'),'Bench score'); type(labelled('Starts at'),'4'); type(labelled('Lowest'),'-5'); type(labelled('Highest'),'200');
  click('＋ Add a step'); type(document.querySelector<HTMLInputElement>('[aria-label="Buttons 5"]')!,'5'); document.querySelector<HTMLButtonElement>('[aria-label=Delete]')!.click(); flushSync();
  document.querySelector('summary')!.click(); flushSync(); type(labelled('Sub-label'),'BENCH'); labelled("Show in Playout's Variables panel").click(); flushSync(); click('Create'); await settle();
  expect(requests.at(-1)?.body).toMatchObject({name:'Bench score',subLabel:'BENCH',type:'number',start:4,min:-5,max:200,steps:[1,2,3,5],inPlayout:false});
});
it('Text quick values add/remove and manual start are saved', async () => {
  seed(); show(VariableDialog,{onclose:vi.fn()}); document.querySelectorAll<HTMLButtonElement>('.types button')[1]!.click(); flushSync();
  type(labelled('Name'),'Period'); type(labelled('Starts at'),'FIRST'); click('＋ Add'); click('＋ Add');
  type(document.querySelector<HTMLInputElement>('[aria-label="Quick values 1"]')!,'FIRST'); type(document.querySelector<HTMLInputElement>('[aria-label="Quick values 2"]')!,'SECOND'); document.querySelector<HTMLButtonElement>('[aria-label=Delete]')!.click(); flushSync(); click('Create'); await settle();
  expect(requests.at(-1)?.body).toMatchObject({type:'text',start:'FIRST',quickValues:['SECOND']});
});
it('Clock Edit validates times and saves direction, extra resets, following and tenths', async () => {
  seed(); show(VariableDialog,{variable:{...clock,id:'shot',remoteName:'shot',follows:clock.id,resetValuesMs:[30000,20000]},onclose:vi.fn()});
  type(labelled('Reset value (↺)'),'bad'); click('Save'); await settle(); expect(document.querySelector('[role=alert]')?.textContent).toContain('Type a time like'); expect(requests).toEqual([]);
  type(labelled('Reset value (↺)'),'42.3'); document.querySelector<HTMLInputElement>('input[type=radio][value=up]')!.click(); click('＋ Add'); document.querySelector<HTMLButtonElement>('[aria-label=Delete]')!.click(); flushSync();
  const follows=labelled('Starts and stops with'); follows.value=''; follows.dispatchEvent(new Event('change',{bubbles:true})); labelled('Tenths under a minute').click(); flushSync(); click('Save'); await settle();
  expect(requests.at(-1)?.body).toMatchObject({type:'clock',direction:'up',resetValuesMs:[42300,20000],follows:null,tenthsUnderMinute:false});
});
it('Data sources table edit, rename, duplicate, delete Undo restores id/value/settings/links, reset confirm', async () => {
  seed(); link(); show(DataSources); click('⋯'); click('Duplicate'); await settle(); expect(requests.at(-1)?.body).toMatchObject({name:'Home score copy',type:'number',value:44});
  click('⋯'); click('Rename'); const name = document.querySelector<HTMLInputElement>('[aria-label=Rename]')!; type(name,'New name'); name.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',bubbles:true})); await settle(); expect(requests.at(-1)?.body).toEqual({name:'New name'});
  click('⋯'); click('Delete…'); closeDialog(ui.dialogs[0]!.id,{button:'delete'}); await settle(); const undo = ui.toasts.find(t => t.action?.label === 'Undo')!; expect(undo).toBeTruthy(); undo.action!.run(); await settle();
  expect([...requests].reverse().find(r => r.path === '/api/v1/variables' && r.body.id)).toMatchObject({body:{id:score.id,value:44,inPlayout:true,remoteName:score.remoteName}});
  expect(requests.at(-1)?.path).toBe('/api/v1/rundown/items/item/links/score');
  click('Reset for a new game…'); expect(ui.dialogs[0]?.body?.join(' ')).toContain('clocks stop'); closeDialog(ui.dialogs[0]!.id,{button:'reset'}); await settle();  expect(requests.at(-1)?.path).toBe('/api/v1/variables/reset-all');
});
it('Edit saves settings, In Playout patches, Copy uses remote request, linked-fields view and no later controls', async () => {
  seed(); link(); show(DataSources); click('⋯'); click('Edit…'); await settle();
  const name = document.querySelector<HTMLInputElement>('[data-custom-modal] input')!; type(name, 'Home points'); click('Save'); await settle();
  expect(requests.at(-1)?.body).toMatchObject({name:'Home points',type:'number',start:0,min:0,max:999,steps:[-1,1,2,3]});
  const checkbox = document.querySelector<HTMLInputElement>('input[aria-label="Home score · In Playout"]')!; checkbox.click(); await settle(); expect(requests.at(-1)?.body).toEqual({inPlayout:false});
  const writeText = vi.fn(async (_text: string) => {}); Object.defineProperty(navigator,'clipboard',{configurable:true,value:{writeText}});
  click('⋯'); click('Copy Companion request ▸'); click('Set'); await settle(); expect(writeText).toHaveBeenCalledWith(`POST ${apiAddress([],8686).replace(/\/api$/,'')}/api/v1/variables/score/set {"value":44}`);
  click('Show linked fields'); expect(document.querySelectorAll('[data-variable-row]')).toHaveLength(1);
  expect(document.body.textContent).not.toMatch(/MANUAL|Back to live|Live from|Add data source|Scoreboard|as a number|value map|Remote name|drag handle/);
});
it('rename Escape cancels even through the shell blur; Enter sends once', async () => {
  seed(); show(DataSources); click('⋯'); click('Rename'); await settle(); type(document.querySelector<HTMLInputElement>('input[aria-label=Rename]')!,'Wrong'); key('Escape'); await settle(); expect(requests).toEqual([]);
  click('⋯'); click('Rename'); await settle(); type(document.querySelector<HTMLInputElement>('input[aria-label=Rename]')!,'Right'); key('Enter'); await settle(); expect(requests.filter(r=>r.method==='PATCH')).toEqual([{path:'/api/v1/variables/score',method:'PATCH',body:{name:'Right'}}]);
});
it('Settings has its own divided Data sources navigation entry', async () => {
  seed(); store.settings.document=wire.settings.document; store.settings.rev=1; show(Settings,{section:'general'}); await settle();
  expect(document.querySelector('nav hr')).not.toBeNull(); click('Data sources ↗'); await settle(); expect(location.hash).toBe('#/datasources');
});
it.each([['text','Text',{name:'Text',type:'text',start:'typed',quickValues:[]}],['yes','Show fouls',{name:'Show fouls',type:'yesNo',start:true}],['choice','Possession',{name:'Possession',type:'text',start:'home',quickValues:['Home','Away']}]])('New from %s derives scalar settings and starts then links', async (keyName,label,expected) => {
  seed(); show(DataPanel); document.querySelector<HTMLButtonElement>(`[aria-label="${label} · ⇄ Link…"]`)!.click(); flushSync(); await settle(); click(`＋ New show variable “${label}”`); await settle();
  expect(requests.find(r=>r.path==='/api/v1/variables')?.body).toEqual(expected); expect(requests.at(-1)?.path).toBe(`/api/v1/rundown/items/item/links/${keyName}`);
});
it('picker search and incompatible rows, recommended format re-PUT, a 422 refusal follows the existing error toast', async () => {
  seed([score,clock,wire.variables.variables[2]!]); show(DataPanel); document.querySelector<HTMLButtonElement>('[aria-label="Text · ⇄ Link…"]')!.click(); flushSync(); await settle();
  const incompatible=document.querySelector<HTMLButtonElement>('.picker .list button:disabled')!;
  expect(incompatible.title).toBe("A Yes/No variable can't feed a text field.");
  const search=document.querySelector<HTMLInputElement>('input[aria-label="Search variables"]')!; search.focus(); key('Space'); expect(requests.some(r=>r.path==='TAKE')).toBe(false);
  const clockButton=[...document.querySelectorAll<HTMLButtonElement>('.picker .list button')].find(b=>b.textContent?.includes('Game clock'))!; clockButton.click(); flushSync();
  expect(document.querySelector<HTMLInputElement>('.picker input[type=radio]:checked')?.value).toBe('mss-tenths');
  click('Link'); await settle(); expect(requests.at(-1)?.body).toEqual({variableId:clock.id});
  configureApi({fetch:async()=>new Response(JSON.stringify(wire.linkIncompatible422),{status:422,headers:{'content-type':'application/problem+json'}})});
  document.querySelector<HTMLButtonElement>('[aria-label="Home score · ⇄ Link…"]')!.click(); flushSync(); await settle(); document.querySelector<HTMLButtonElement>('.picker .list button')!.click(); await settle(); expect(ui.toasts.at(-1)?.text).toBe(wire.linkIncompatible422.title);
});
it('matching text types link immediately with the default omitted, with keyboard picker selection', async () => {
  const text = wire.variables.variables[1]!;
  seed([text]); show(DataPanel); document.querySelector<HTMLButtonElement>('[aria-label="Text · ⇄ Link…"]')!.click(); flushSync(); await settle();
  key('ArrowDown'); key('Enter'); await settle();
  expect(requests.at(-1)?.body).toEqual({variableId:text.id});
  expect(item().links.text).toEqual({variableId:text.id,format:'identity'});
  expect(document.querySelector('.picker')).toBeNull();
});
it('Changes line counts links across every item, not only the selected item', () => {
  seed(); link(); const other={...JSON.parse(JSON.stringify(item())),id:'other',name:'Other',takeId:13}; other.links.text={variableId:score.id,format:'as-is'}; store.document!.items.push(other); show(DataPanel); field('score').focus(); flushSync(); expect(document.body.textContent).toContain('Changes Home score everywhere: 3 fields use it');
});
it('delete event and delete response coalesce into one Undo toast that expires at 10 seconds', async () => {
  vi.useFakeTimers();
  try {
    seed(); variables.frame({epoch:'test',rev:2,kind:'variableDeleted',payload:{id:score.id,unlinked:[{itemId:'item',fieldKey:'score'}]}});
    deleteUndoToast(score.id,'deleted',{label:'Undo',run:vi.fn()}); expect(ui.toasts).toHaveLength(1); expect(ui.toasts[0]?.text).toContain('10 Scorebug · Home score');
    await vi.advanceTimersByTimeAsync(9999); expect(ui.toasts[0]?.action?.label).toBe('Undo'); await vi.advanceTimersByTimeAsync(1); expect(ui.toasts).toHaveLength(0);
  } finally { vi.useRealTimers(); }
});
it('local preferences tolerate absent, corrupt and denied storage', () => {
  expect(readPreference('variables-collapsed')).toBeUndefined(); localStorage.setItem('noplayout.s1.variables-collapsed','broken'); expect(readPreference('variables-collapsed')).toBeUndefined();
  const read=vi.spyOn(Storage.prototype,'getItem').mockImplementation(()=>{throw new Error('denied');}); const write=vi.spyOn(Storage.prototype,'setItem').mockImplementation(()=>{throw new Error('denied');});
  expect(readPreference('variables-collapsed')).toBeUndefined(); expect(()=>writePreference('variables-collapsed',true)).not.toThrow(); read.mockRestore(); write.mockRestore();
});
it.each([0,1,3,5])('remote deletion with %s fields keeps the headline and has no Undo', n => {
  seed(); show(DataSources);
  const keys = ['score','text','hidden','choice','yes'].slice(0,n);
  variables.frame({epoch:'test',rev:2,kind:'variableDeleted',payload:{id:score.id,unlinked:keys.map(fieldKey=>({itemId:'item',fieldKey}))}}); flushSync();
  expect(ui.toasts).toHaveLength(1); const t=ui.toasts[0]!;
  expect(t.text.startsWith('Home score deleted.')).toBe(true); expect(t.action).toBeUndefined();
  if (n===0) expect(t.text).toBe('Home score deleted.');
  if (n===1) expect(t.text).toBe('Home score deleted. 10 Scorebug · Home score is now typed.');
  if (n===3) expect(t.text).toBe('Home score deleted. 3 fields are now typed: 10 Scorebug · Home score, 10 Scorebug · Text, 10 Scorebug · Game clock.');
  if (n===5) { expect(t.text).toContain('5 fields are now typed:'); expect(t.text).toContain('+2 more.'); expect(t.text).not.toContain('Possession'); }
});
it('a delayed delete event preserves this window Undo and the full headline', async () => {
  seed(); link(); show(DataSources); click('⋯'); click('Delete…');
  expect(ui.dialogs[0]?.body?.[0]).toContain('1 field is linked to it. It becomes a typed field and keeps 44:');
  closeDialog(ui.dialogs[0]!.id,{button:'delete'}); await settle();
  variables.frame({epoch:'test',rev:2,kind:'variableDeleted',payload:{id:score.id,unlinked:[{itemId:'item',fieldKey:'score'}]}}); flushSync();
  expect(ui.toasts).toHaveLength(1); expect(ui.toasts[0]?.action?.label).toBe('Undo');
  expect(ui.toasts[0]?.text).toBe('Home score deleted. 10 Scorebug · Home score is now typed.');
});
it('linked type cards and help share the complete type-lock sentence', () => {
  seed(); link(); show(VariableDialog,{variable:score,onclose:vi.fn()});
  const message="Fields are linked to this variable, so its type can't change. Make a new variable instead.";
  expect(document.body.textContent).toContain(message);
  const cards=[...document.querySelectorAll<HTMLButtonElement>('.types button')]; expect(cards).toHaveLength(4);
  expect(cards.every(c=>c.disabled && c.title===message)).toBe(true);
});
it('a variable-route 404 after +2 toasts the local name, not the slug', async () => {
  seed(); show(VariablesPanel);
  configureApi({fetch:async()=>new Response(JSON.stringify(wire.variable404),{status:404,headers:{'content-type':'application/problem+json'}})});
  click('+2'); await settle(); expect(ui.toasts.at(-1)?.text).toBe('Home score was deleted.');
});
it('N3 empty Hide stays disabled for click and Enter', async () => {
  seed(); link(); show(DataPanel); click('Choose…');
  expect(button('Hide').disabled).toBe(true);key('Enter');await settle();expect(requests).toEqual([]);
});
it('N5 New short-clock tenths default tracks reset until the operator explicitly chooses', async () => {
  seed();show(VariableDialog,{onclose:vi.fn()});document.querySelectorAll<HTMLButtonElement>('.types button')[3]!.click();flushSync();
  expect(labelled('Tenths under a minute').checked).toBe(true);
  type(labelled('Reset value (↺)'),'1:00');expect(labelled('Tenths under a minute').checked).toBe(false);
  type(labelled('Reset value (↺)'),'30');expect(labelled('Tenths under a minute').checked).toBe(false);
  labelled('Tenths under a minute').click();flushSync();type(labelled('Reset value (↺)'),'20');expect(labelled('Tenths under a minute').checked).toBe(true);
  type(labelled('Name'),'Short');click('Create');await settle();expect(requests.at(-1)?.body.tenthsUnderMinute).toBe(true);
});
it('B2 first Suggested row keeps the initial keyboard highlight', async () => {
  seed([clock,{...score,id:'away',name:'Away score'},score]);show(DataPanel);
  document.querySelector<HTMLButtonElement>('[aria-label="Home score · ⇄ Link…"]')!.click();flushSync();await settle();
  expect(document.querySelector('.picker .active b')?.textContent).toBe('Home score');key('Enter');await settle();expect(requests.at(-1)?.body.variableId).toBe(score.id);
});
it('N8 own clock switch warns only when linked, amber only while on', async () => {
  seed();const props=manifest.schema!.properties as Record<string,unknown>;props.ownClock={type:'boolean',title:'Clock running'};item().data.ownClock=false;link('hidden',clock,'mss');show(DataPanel);
  expect(document.querySelector('.clock-warning')?.textContent).toBe('Leave off: the Game clock variable runs it');expect(document.querySelector('.clock-warning.warn')).toBeNull();
  item().data.ownClock=true;flushSync();expect(document.querySelector('.clock-warning.warn')).not.toBeNull();
  delete props.ownClock;
});
it('N6 Remote has number and clock example requests, each with Copy', async () => {
  seed();show(Remote,{doc:wire.settings.document,errors:[],onedit:vi.fn()});await settle();
  const table=document.querySelector('[data-testid=remote-variables]')!;
  expect(table.textContent).toContain('Request (example: Home score, Game clock)');
  expect(table.querySelectorAll('tbody tr')).toHaveLength(5);expect(table.querySelectorAll('button')).toHaveLength(5);
  expect(table.textContent).toContain('/game/start');expect(table.textContent).toContain('/game/stop');expect(table.textContent).toContain('/game/set');
});
it('Remote variable requests use first number remote name, absent without variables', async () => {
  seed(); show(Remote,{doc:wire.settings.document,errors:[],onedit:vi.fn()}); expect(document.querySelector('[data-testid=remote-variables]')?.textContent).toContain('/api/v1/variables/score/set');
  variables.frame({epoch:'test',rev:2,kind:'variables',payload:{variables:[]}}); flushSync(); expect(document.querySelector('[data-testid=remote-variables]')).toBeNull(); await settle();
});

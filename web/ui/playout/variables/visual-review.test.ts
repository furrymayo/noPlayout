// @vitest-environment happy-dom
import { afterEach, expect, it, vi } from 'vitest';
import { rankVariables } from '../data/link/model.ts';
import { popup } from '../data/link/popup.ts';
import { resetTransitions } from '../../datasources/model.ts';
import { displayClock } from '../../lib/variable-labels.ts';
import { pageEnd, rowHeight } from './panel-model.ts';
import { variablesW as V } from '../../wording/variables.ts';
import { datasourcesW as D } from '../../wording/datasources.ts';
import * as wire from '../../lib/__fixtures__/engine-wire.ts';
import type { VariableView } from '../../lib/types.ts';
const number = (name: string, i = 0): Extract<VariableView, {type:'number'}> => ({ ...wire.variableCreate, id: String(i), name, value: 44, start: 0, display: '44' });
const clock = { ...wire.variableStart, type: 'clock' as const, running: false, anchorServerUs: null, name: 'Game clock', valueMs: 463000, resetValuesMs: [1200000], tenthsUnderMinute: true };

afterEach(() => { document.body.innerHTML = ''; vi.restoreAllMocks(); });
it('B2 uses only normalized name matches, caps three, and keeps the rest once in panel order', () => {
  const items = ['Away score','home_score','HomeScore','HOME SCORE','Home score','Home fouls'].map(number);
  const { suggested, others } = rankVariables(items, 'Home score', 'integer');
  expect(suggested.map(v => v.name)).toEqual(['home_score','HomeScore','HOME SCORE']);
  expect(others.map(v => v.name)).toEqual(['Away score','Home score','Home fouls']);
  expect(new Set([...suggested,...others].map(v => v.id)).size).toBe(items.length);
});
it('B2 falls back to at most three same-type variables only without name matches; search normalizes too', () => {
  const items = ['A','B','C','D'].map(number);
  expect(rankVariables(items, 'Unmatched', 'number').suggested.map(v => v.name)).toEqual(['A','B','C']);
  const text = { ...wire.variables.variables[1]!, id: 'text', name: 'Home_score' };
  const ranked = rankVariables([...items,text], 'Home score', 'integer');
  expect(ranked.suggested).toEqual([text]); // name rank is independent of compatibility; refusal stays visible
  expect(rankVariables([...items,text], 'Home score', 'text', 'HOMESCORE').suggested).toEqual([text]);
});
it('B1/N1 fits complete 52/60 px rows and preserves panel order for page cues', () => {
  const items = [clock, { ...clock, id: 'shot', follows: clock.id }, number('Home'), number('Away'), number('Period')];
  expect(items.map(rowHeight)).toEqual([52,60,52,52,52]);
  expect(pageEnd(items, 0, 267)).toBe(4);
  expect(pageEnd(items, 0, 268)).toBe(5);
  expect(pageEnd(items, 2, 104)).toBe(4);
  expect(V.ABOVE(2,'Game clock, Shot clock')).toBe('↑ 2 above · Game clock, Shot clock');
  expect(V.BELOW(8,'Home fouls, Away fouls')).toBe('8 more ↓ · Home fouls, Away fouls');
});
it('B4 lists only changes in panel order, caps four and formats clocks, booleans and empties', () => {
  const shot = { ...clock, id:'shot', name:'Shot clock', valueMs:18000, resetValuesMs:[30000], tenthsUnderMinute:false };
  const yes = { ...wire.variables.variables[2]!, name:'Show fouls', value:true, start:false } as VariableView;
  const text = { ...wire.variables.variables[1]!, name:'Sponsor line', value:'Sponsor', start:'' } as VariableView;
  const unchanged = { ...number('Unchanged'), value:0 };
  expect(resetTransitions([clock,shot,number('Home score'),number('Away score'),yes,text,unchanged],0)).toBe('Game clock 7:43 → 20:00, Shot clock 18 → 30, Home score 44 → 0, Away score 44 → 0 and 2 more.');
  expect(resetTransitions([yes,text,unchanged],0)).toBe('Show fouls Yes → No, Sponsor line Sponsor → (empty).');
  expect(resetTransitions([unchanged],0)).toBe('');
  expect(D.RESET_FOLLOW('10 Scorebug')).toBe('Linked fields follow at once, including 10 Scorebug on air.');
  expect(D.RESET_FOLLOW('')).toBe('Linked fields follow at once.');
});
it('N5 a short clock without tenths has whole-second panel labels; Game clock keeps its format', () => {
  expect(displayClock({...clock,resetValuesMs:[30000,20000],tenthsUnderMinute:false},18000)).toBe('18');
  expect(displayClock(clock,42300)).toBe('42.3');
  expect(displayClock(clock,463000)).toBe('7:43');
});
it('W/N3 agree in singular and empty states', () => {
  expect(V.CHANGES('Home score',1)).toBe('Changes Home score everywhere: 1 field uses it');
  expect(D.DELETE_BODY(1,'44','10 Scorebug · Home score','Home score')).toContain('1 field is linked to it.');
  expect(V.HIDE(0)).toBe('Hide'); expect(V.HIDE(1)).toBe('Hide 1');
});
it.each([
  [100,140,200,144], // below
  [650,690,200,446], // flip above
  [350,390,600,184], // neither side fits: use entire safe area
])('B3 anchors %s..%s with popup height %s above the real transport', async (top,bottom,height,expected) => {
  const parent=document.createElement('div'), node=document.createElement('div'), bar=document.createElement('div');
  parent.append(node);document.body.append(parent,bar);bar.dataset.testid='transport';
  vi.spyOn(parent,'getBoundingClientRect').mockReturnValue({left:100,top,bottom} as DOMRect);
  vi.spyOn(node,'getBoundingClientRect').mockReturnValue({width:540,height} as DOMRect);
  vi.spyOn(bar,'getBoundingClientRect').mockReturnValue({top:800} as DOMRect);
  Object.defineProperty(window,'innerHeight',{value:1080,configurable:true});
  const action=popup(node,vi.fn()); await Promise.resolve();
  expect(node.style.top).toBe(`${expected}px`);expect(node.style.maxHeight).toBe('768px');
  action.destroy();
});
it('B3 outside pointerdown closes without preventing the transport button click', async () => {
  const parent=document.createElement('div'), node=document.createElement('div'), button=document.createElement('button');
  parent.append(node);document.body.append(parent,button);
  const run=vi.fn(), close=vi.fn(); button.onclick=run;
  const action=popup(node,close);await Promise.resolve();
  const event=new PointerEvent('pointerdown',{bubbles:true,cancelable:true});
  button.dispatchEvent(event);button.click();
  expect(close).toHaveBeenCalledOnce();expect(event.defaultPrevented).toBe(false);expect(run).toHaveBeenCalledOnce();action.destroy();
});

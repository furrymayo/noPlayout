// @vitest-environment happy-dom
import {afterEach,expect,it,vi} from 'vitest';
import {flushSync,mount,unmount} from 'svelte';
import type {Document} from '../../shared/designed';
import example from '../../../fixtures/designed/contract-example/document.json';
import Properties from './Properties.svelte';
import {bindProperty,changeClockValueUnit,DraftHistory,setEditorFlag} from './model/draft';
const doc=()=>{const d=structuredClone(example) as Document;d.editor={elements:{}};const c=d.elements.find(e=>e.id==='timer')!;if(c.kind!=='clock')throw new Error();c.properties.valueField='elapsed';delete c.bindings.valueMs;return d;};
const clock=(d:Document)=>{const e=d.elements.find(e=>e.id==='timer')!;if(e.kind!=='clock')throw new Error();return e;};
let instance:ReturnType<typeof mount>|undefined;
afterEach(async()=>{if(instance)await unmount(instance);instance=undefined;document.body.innerHTML='';});
it('shows Value in only with a Value field, defaults omitted units to milliseconds and sends a seconds transaction',()=>{
  const d=doc(),change=vi.fn();instance=mount(Properties,{target:document.body,props:{document:d,elementId:'timer',onDocumentChange:change,onError:vi.fn()}});flushSync();
  const input=document.querySelector('[data-testid="clock-value-unit"]') as HTMLSelectElement;expect(input).not.toBeNull();expect(input.value).toBe('ms');expect([...input.options].map(o=>o.textContent)).toEqual(['[wording:edit.milliseconds]','[wording:edit.seconds]']);
  input.value='s';input.dispatchEvent(new Event('change',{bubbles:true}));flushSync();expect(change).toHaveBeenCalledOnce();expect(clock(change.mock.calls[0][0]).properties).toMatchObject({valueField:'elapsed',valueUnit:'s'});expect(clock(d).properties.valueUnit).toBeUndefined();
});
it('does not offer a unit on an internal clock without a Value field',()=>{
  const d=doc();delete clock(d).properties.valueField;clock(d).properties.source='internal';instance=mount(Properties,{target:document.body,props:{document:d,elementId:'timer',onDocumentChange:vi.fn(),onError:vi.fn()}});flushSync();expect(document.querySelector('[data-testid="clock-value-unit"]')).toBeNull();
});
it('scalar Value binding uses the dedicated field reference so its unit can be edited without duplicate bindings',()=>{
  const d=doc();delete clock(d).properties.valueField;clock(d).properties.source='internal';const next=bindProperty(d,'timer','valueMs',{fieldId:'elapsed'});expect(clock(next).properties).toMatchObject({source:'internal',valueField:'elapsed'});expect(clock(next).bindings.valueMs).toBeUndefined();expect(clock(next).properties.valueUnit).toBeUndefined();
});
it('unbind and conversion to a List binding remove the unit together with the dedicated Value field',()=>{
  const d=doc();clock(d).properties.valueUnit='s';const next=bindProperty(d,'timer','valueMs');expect(clock(next).properties.valueField).toBeUndefined();expect(clock(next).properties.valueUnit).toBeUndefined();
  d.fields.push({id:'times',label:'Times',kind:'list',items:{kind:'number'},required:false,default:[10]});const list=bindProperty(d,'timer','valueMs',{fieldId:'times',index:0});expect(clock(list).properties.valueField).toBeUndefined();expect(clock(list).properties.valueUnit).toBeUndefined();expect(clock(list).bindings.valueMs).toEqual({fieldId:'times',index:0});
});
it('validates units at the control edge and respects inherited locks',()=>{
  const d=doc();expect(()=>changeClockValueUnit(d,'timer','minutes')).toThrow();delete clock(d).properties.valueField;expect(()=>changeClockValueUnit(d,'timer','s')).toThrow();
  const locked=setEditorFlag(doc(),'root','locked',true);expect(()=>changeClockValueUnit(locked,'timer','s')).toThrow();expect(()=>changeClockValueUnit(doc(),'bar','s')).toThrow();
});
it('unit changes are ordinary undoable draft transactions, without changing field defaults or initial milliseconds',()=>{
  const d=doc(),history=new DraftHistory(d,2);history.change(changeClockValueUnit(d,'timer','s'),{transactionId:'unit'});expect(clock(history.document).properties.initialMs).toBe(clock(d).properties.initialMs);expect(history.document.fields).toEqual(d.fields);expect(history.undo()).toBe(true);expect(clock(history.document).properties.valueUnit).toBeUndefined();expect(history.redo()).toBe(true);expect(clock(history.document).properties.valueUnit).toBe('s');
});

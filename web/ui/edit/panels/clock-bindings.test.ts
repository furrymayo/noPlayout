import {describe,expect,it} from 'vitest';
import example from '../../../../fixtures/designed/contract-example/document.json';
import type {Document,Element} from '../../../shared/designed';
import {bindField,changeField} from '../fields/model';
function setup(){
  const document=structuredClone(example)as Document;
  document.fields.push({id:'clockValue',label:'Clock value',required:false,kind:'number',default:65},{id:'clockRunning',label:'Clock running',required:false,kind:'boolean',default:true},{id:'numberList',label:'Numbers',required:false,kind:'list',items:{kind:'number'},default:[90]},{id:'booleanList',label:'Running values',required:false,kind:'list',items:{kind:'boolean'},default:[false]});
  const clock=document.elements.find((e):e is Extract<Element,{kind:'clock'}>=>e.kind==='clock')!;
  clock.properties.source='data';clock.properties.valueField='clockValue';clock.properties.valueUnit='s';clock.properties.runningField='clockRunning';
  clock.bindings.valueMs={fieldId:'clockValue'};clock.bindings.running={fieldId:'clockRunning'};
  return{document,clock};
}
function clockOf(document:Document){return document.elements.find((e):e is Extract<Element,{kind:'clock'}>=>e.kind==='clock')!;}
describe('D8 dedicated clock binding consistency',()=>{
  it.each([undefined,'ms','s']as const)('binds a scalar value without a duplicate or changing Source/unit %s',unit=>{
    const{document,clock}=setup();if(unit===undefined)delete clock.properties.valueUnit;else clock.properties.valueUnit=unit;
    const before=structuredClone(document),next=bindField(document,clock.id,'valueMs','clockValue'),bound=clockOf(next);
    expect(bound.properties).toMatchObject({source:'data',valueField:'clockValue',runningField:'clockRunning'});expect(bound.properties.valueUnit).toBe(unit);expect(bound.bindings.valueMs).toBeUndefined();expect(document).toEqual(before);
  });
  it('unbinds both legacy and dedicated value references and removes the value unit',()=>{
    const{document,clock}=setup(),next=bindField(document,clock.id,'valueMs'),unbound=clockOf(next);
    expect(Object.hasOwn(unbound.properties,'valueField')).toBe(false);expect(Object.hasOwn(unbound.properties,'valueUnit')).toBe(false);expect(unbound.bindings.valueMs).toBeUndefined();expect(unbound.properties.runningField).toBe('clockRunning');expect(unbound.properties.source).toBe('data');expect(clock.properties.valueUnit).toBe('s');
  });
  it('converts a value to an explicitly indexed List binding and clears scalar units/references',()=>{
    const{document,clock}=setup(),next=bindField(document,clock.id,'valueMs','numberList',0),bound=clockOf(next);
    expect(bound.bindings.valueMs).toEqual({fieldId:'numberList',index:0});expect(Object.hasOwn(bound.properties,'valueField')).toBe(false);expect(Object.hasOwn(bound.properties,'valueUnit')).toBe(false);expect(bound.properties.source).toBe('data');
    const scalar=clockOf(bindField(next,clock.id,'valueMs','clockValue'));expect(scalar.properties.valueField).toBe('clockValue');expect(scalar.properties.valueUnit).toBeUndefined();expect(scalar.bindings.valueMs).toBeUndefined();
  });
  it('rejects invalid/missing List selectors without clearing the original references',()=>{
    const{document,clock}=setup(),before=structuredClone(document);
    for(const index of [undefined,-1,1])expect(()=>bindField(document,clock.id,'valueMs','numberList',index)).toThrow();expect(()=>bindField(document,clock.id,'valueMs','clockRunning')).toThrow();expect(document).toEqual(before);
  });
  it('binds/unbinds running with the same scalar/List duplicate handling, without changing the value unit',()=>{
    const{document,clock}=setup();let next=bindField(document,clock.id,'running','clockRunning'),bound=clockOf(next);
    expect(bound.properties.runningField).toBe('clockRunning');expect(bound.bindings.running).toBeUndefined();expect(bound.properties.valueUnit).toBe('s');
    next=bindField(next,clock.id,'running','booleanList',0);bound=clockOf(next);expect(bound.properties.runningField).toBeUndefined();expect(bound.bindings.running).toEqual({fieldId:'booleanList',index:0});expect(bound.properties.valueUnit).toBe('s');
    bound=clockOf(bindField(next,clock.id,'running'));expect(bound.properties.runningField).toBeUndefined();expect(bound.bindings.running).toBeUndefined();expect(bound.properties.valueField).toBe('clockValue');expect(bound.properties.valueUnit).toBe('s');
  });
  it('renames a dedicated scalar reference without losing its seconds unit',()=>{
    const{document,clock}=setup();delete clock.bindings.valueMs;const field=document.fields.find(f=>f.id==='clockValue')!;
    const next=clockOf(changeField(document,field.id,{...field,id:'renamedClockValue'}));expect(next.properties.valueField).toBe('renamedClockValue');expect(next.properties.valueUnit).toBe('s');
  });
});

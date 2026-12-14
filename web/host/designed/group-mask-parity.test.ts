// @vitest-environment happy-dom
// D9: additive helper metadata must come from the SAME frame the DOM projects.
import {afterEach,expect,it} from 'vitest';
import {advance,canonicalState,evaluate,evaluateTransforms,frameTransforms} from '../../designed/evaluator';
import {DesignedSurface} from '../../designed/surface';
import {document as fixture,transform} from './support';
afterEach(()=>document.body.replaceChildren());
it('D9 group masks match evaluated properties and DOM clipping for bindings, tracks and carried segment entry',()=>{
  const d=fixture();d.fields.push({kind:'choice',id:'mask',label:'Mask',default:'ellipse',required:false,choices:[{value:'none',label:'None'},{value:'rectangle',label:'Rectangle'},{value:'ellipse',label:'Ellipse'}]});
  d.elements.push({kind:'group',id:'group',name:'Group',transform:{...transform},bindings:{mask:{fieldId:'mask'}},properties:{mask:'none'}});
  d.segments[0].tracks.push({elementId:'group',property:'mask',keyframes:[{timeMs:0,value:'rectangle',easing:{kind:'snap'}},{timeMs:500,value:'ellipse',easing:{kind:'snap'}},{timeMs:1000,value:'none',easing:{kind:'snap'}}]});
  const node=document.createElement('div');document.body.append(node);const surface=new DesignedSurface(d,node);
  try{for(const [segment,time] of [['in',0],['in',500],['in',1000],['step',0]] as const){
    const state=canonicalState(d,'a'.repeat(64),{mask:'ellipse'},segment),frame=evaluate(d,state,advance(state.currentSegment!.startTs,time));surface.paint(frame);
    const direct=frameTransforms(d,frame),helper=evaluateTransforms(d,{mask:'ellipse'},segment,time);
    expect(helper).toEqual(direct);expect(helper.group.mask).toBe(frame.properties.group.mask);expect(helper.r.mask).toBeUndefined();
    const group=node.querySelector<HTMLElement>('[data-designed-id="group"]')!,mask=helper.group.mask;
    expect(group.style.clipPath).toBe(mask==='ellipse'?'ellipse(50% 50% at 50% 50%)':mask==='rectangle'?'inset(0)':'none');expect(group.style.overflow).toBe(mask==='none'?'visible':'hidden');
  }}finally{surface.dispose();}
});

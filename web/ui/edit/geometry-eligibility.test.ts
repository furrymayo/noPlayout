import {expect,it} from 'vitest';
import type {Document} from '../../shared/designed';
import example from '../../../fixtures/designed/contract-example/document.json';
import {hasStaticGeometry} from './canvas/geometry';
it('handle eligibility considers only geometric tracks/bindings on the element and its ancestors',()=>{
  const d=structuredClone(example) as Document;d.elements.forEach(e=>e.bindings={});d.segments.forEach(s=>s.tracks=[]);d.updateTransitions=[];
  const text=d.elements.find(e=>e.id==='title')!;
  d.segments[0].tracks.push({elementId:text.id,property:'opacity',keyframes:[{timeMs:0,value:0,easing:{kind:'linear'}}]});
  d.elements.find(e=>e.id==='bar')!.bindings.x={fieldId:'elapsed'};
  expect(hasStaticGeometry(d,text.id)).toBe(true);
  d.updateTransitions.push({fieldId:'headline',segmentId:'in',durationMs:100,tracks:[{elementId:'root',property:'x',keyframes:[{timeMs:0,value:10,easing:{kind:'linear'}}]}]});
  expect(hasStaticGeometry(d,text.id)).toBe(false);
});

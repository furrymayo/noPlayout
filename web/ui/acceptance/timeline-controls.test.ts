import {expect,it} from 'vitest';
import {scenarios} from './scenarios';
it('provides F4 a declared segment containing all three clock sample points',()=>{
  expect(scenarios.F4).toContainEqual({kind:'input',target:'u2-duration',value:'65000'});
});
it('F6 authors a bound text value and real update keys, not an empty transition',()=>{
  expect(scenarios.F6).toContainEqual({kind:'input',target:'binding-text',value:'message'});
  expect(scenarios.F6).toContainEqual({kind:'input',target:'u2-update-track-property',value:'text'});
  expect(scenarios.F6).toContainEqual({kind:'input',target:'u2-update-key-time',value:'300'});
});

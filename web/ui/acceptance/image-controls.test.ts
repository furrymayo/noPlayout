import {expect,it} from 'vitest';
import {scenarios} from './scenarios';
it('authors a real list item and another choice, and never clicks the hidden image file input',()=>{
  expect(scenarios.F5).toContainEqual({kind:'click',target:'u2-field-default-add'});
  expect(scenarios.F5).toContainEqual({kind:'click',target:'u2-choice-add'});
  for(const actions of Object.values(scenarios))expect(actions.some(a=>a.target==='u2-field-image-upload')).toBe(false);
});

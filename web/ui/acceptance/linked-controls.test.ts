import {expect,it} from 'vitest';
import {f4Linked,scenarios} from './scenarios';
it('uses the published Number binding and unit selectors, with no unresolved integration stub',()=>{
  const sequence=f4Linked.author();
  expect(sequence).toContainEqual({kind:'click',target:'bind-valueMs'});
  expect(sequence).toContainEqual({kind:'input',target:'binding-valueMs',value:'clockValueSeconds'});
  expect(sequence).toContainEqual({kind:'input',target:'clock-value-unit',value:'s'});
});
it('finishes native authoring with a real ZIP folder picker, not a browser anchor interception',()=>{
  for(const sequence of [...Object.values(scenarios),f4Linked.author()]){
    expect(sequence).toContainEqual({kind:'check',target:'u2-export-zip',checked:true,scope:'u2-export-dialog'});
    expect(sequence).toContainEqual({kind:'picker',target:'u2-export-dialog::u2-export-download',asset:'native-destination'});
  }
});
it('records actual F7 In and Out opacity tracks, not an unanimated lower-third inventory',()=>{
  expect(scenarios.F7.filter(a=>a.kind==='input'&&a.target==='u2-track-property'&&a.value==='opacity')).toHaveLength(6);
  expect(scenarios.F7.filter(a=>a.kind==='input'&&a.target==='property-opacity'&&a.value==='0')).toHaveLength(3);
});

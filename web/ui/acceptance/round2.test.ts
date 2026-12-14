// @vitest-environment happy-dom
import {describe,expect,it} from 'vitest';
import {run} from './driver.ts';
import {execute,scenarios} from './scenarios.ts';
describe('D7 scoped controls and fixture corrections (logic only)',()=>{
  it('targets only the exact panel and refuses ambiguous/missing panel scopes',async()=>{
    document.body.innerHTML='<section data-testid="left"><button data-testid="same">Left</button></section><section data-testid="right"><button data-testid="same">Right</button></section>';
    let clicked='';for(const b of document.querySelectorAll('button'))b.onclick=()=>{clicked=b.textContent!;};
    expect((await run([{kind:'click',target:'left::same'}],30))[0].status).toBe('passed');expect(clicked).toBe('Left');
    expect((await run([{kind:'click',target:'same',scope:'right'}],30))[0].status).toBe('passed');expect(clicked).toBe('Right');
    expect((await run([{kind:'click',target:'missing::same'}],30))[0].status).toBe('failed');
    document.querySelector('section')!.dataset.testid='right';
    expect((await run([{kind:'click',target:'right::same'}],30))[0].status).toBe('failed');
  });
  it('checks actual checkbox/value state, not just dispatched events',async()=>{
    document.body.innerHTML='<input type="checkbox" data-testid="fit"><input data-testid="width" value="600">';
    expect((await run([{kind:'check',target:'fit',checked:true},{kind:'expectChecked',target:'fit',checked:true},{kind:'expectValue',target:'width',value:'600'}],30)).every(r=>r.status==='passed')).toBe(true);
    expect((await run([{kind:'expectValue',target:'width',value:'999'}],30))[0].status).toBe('failed');
  });
  it('records an explicit shrink toggle and visible width read-back in F2',()=>{
    expect(scenarios.F2).toContainEqual({kind:'check',target:'property-shrinkToFit',checked:true});
    expect(scenarios.F2).toContainEqual({kind:'expectChecked',target:'property-shrinkToFit',checked:true});
    expect(scenarios.F2).toContainEqual({kind:'expectValue',target:'property-width',value:'519.5'});
  });
  it('starts the picker on add-image and waits for the newly created tree control',async()=>{
    document.body.innerHTML='<section data-testid="elements"><button data-testid="element-old">Old</button></section><button data-testid="add-image">Add</button>';
    let target='';
    const result=await execute([{kind:'picker',target:'add-image',asset:'image-a',createdAs:'image'},{kind:'click',target:'element-$image'}],async t=>{
      target=t;setTimeout(()=>{document.querySelector('section')!.insertAdjacentHTML('beforeend','<button data-testid="element-new">New</button>');},40);
    });
    expect(target).toBe('add-image');expect(result.status).toBe('passed');
    for(const actions of [scenarios.F3,scenarios.F5]){
      expect(actions.filter(a=>a.kind==='click'&&a.target==='add-image')).toHaveLength(0);
      expect(actions.some(a=>a.kind==='picker'&&a.target==='add-image'&&a.createdAs)).toBe(true);
    }
  });
});

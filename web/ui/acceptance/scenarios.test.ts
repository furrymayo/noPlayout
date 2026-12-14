// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest';
import { scenarios, f6Points, f4Linked, execute, type RecordedAction } from './scenarios.ts';

describe('compiled M5 scenario recordings (logic only)',()=>{
  it('starts all seven from actual New controls and finishes through Save/Export',()=>{
    expect(Object.keys(scenarios)).toEqual(['F1','F2','F3','F4','F5','F6','F7']);
    for(const sequence of Object.values(scenarios)){
      expect(sequence.slice(0,4).map(a=>a.target)).toEqual(['mode-edit','u2-library-new','u2-library-name','u2-library-confirm']);
      expect(sequence.some(a=>a.target==='edit-save')).toBe(true);
      expect(sequence.at(-1)?.target).toBe('u2-export-download');
    }
  });
  it('keeps millisecond and D1 seconds authoring separate and records the S1 sequence',()=>{
    expect(scenarios.F4.some(a=>a.kind==='input'&&a.target==='u2-field-default'&&a.value==='65000')).toBe(true);
    expect(f4Linked.valueUnit).toBe('s');expect(f4Linked.format).toBe('seconds');
    expect(f4Linked.author({valueField:'fixture-value-field',valueUnit:'fixture-unit'})).toContainEqual({kind:'input',target:'fixture-unit',value:'s'});
    const steps=f4Linked.playback('item','variable','game-clock');
    expect(steps.filter(s=>'method'in s).map(s=>s.route)).toEqual([
      '/api/v1/rundown/items/item/links/clockValueSeconds','/api/v1/variables/game-clock/set',
      '/api/v1/variables/game-clock/start','/api/v1/variables/game-clock/stop',
      '/api/v1/variables/game-clock/set','/api/v1/variables/game-clock/start',
    ]);
    expect(steps.filter(s=>'transport'in s).map(s=>s.transport)).toEqual(['out','take']);
    expect(steps.filter(s=>'observe'in s)).toHaveLength(5);
  });
  it('predeclares five immutable sample times for each F6 segment',()=>{
    expect(f6Points).toHaveLength(20);
    for(const segment of ['in','step1','step2','out'])expect(f6Points.filter(p=>p.segment===segment).map(p=>p.timeMs)).toEqual([0,250,500,750,1000]);
  });
  it('resolves generated ids from controls only and retains the input recording',async()=>{
    document.body.innerHTML='<select data-testid="segments"><option value="random-id">In</option></select><button data-testid="play-random-id">Go</button>';
    let clicked=false;document.querySelector('button')!.onclick=()=>clicked=true;
    const result=await execute([{kind:'rememberOption',target:'segments',label:'In',as:'in'},{kind:'click',target:'play-$in'}]);
    expect(result.status).toBe('passed');expect(clicked).toBe(true);expect(result.actions).toHaveLength(2);
  });
  it('opens details using its ordinary summary control',async()=>{
    document.body.innerHTML='<details data-testid="advanced"><summary>Advanced</summary><input></details>';
    const result=await execute([{kind:'click',target:'advanced'}]);
    expect(result.status).toBe('passed');expect(document.querySelector('details')!.open).toBe(true);
  });
  it('keeps an already disclosed panel open',async()=>{
    document.body.innerHTML='<details data-testid="advanced" open><summary>Advanced</summary></details>';
    const result=await execute([{kind:'disclose',target:'advanced'}]);
    expect(result.status).toBe('passed');expect(document.querySelector('details')!.open).toBe(true);
  });
  it('refuses an option that is absent rather than silently unbinding',async()=>{
    document.body.innerHTML='<select data-testid="binding"><option value="">None</option><option value="known">Known</option></select>';
    let changed=false;document.querySelector('select')!.onchange=()=>changed=true;
    const result=await execute([{kind:'input',target:'binding',value:'absent'}]);
    expect(result.status).toBe('failed');expect(changed).toBe(false);
  });
  it('never replaces a native picker with FileList injection or API authoring',async()=>{
    const result=await execute([{kind:'picker',target:'image-file',asset:'image-a'}]);
    expect(result.status).toBe('blocked');expect(result.reason).toContain('native picker');
  });
  it('stops on missing generated ids rather than acting on another element',async()=>{
    const actions:RecordedAction[]=[{kind:'click',target:'element-$missing'}];
    expect((await execute(actions)).status).toBe('failed');
  });
});

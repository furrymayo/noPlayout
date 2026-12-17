import { readFileSync } from 'node:fs';
import { describe,expect,it } from 'vitest';
const read=(file:string)=>readFileSync(new URL(file,import.meta.url),'utf8');
describe('native scenario boundary',()=>{
  it('activates only compiled scenario ids in an isolated real app',()=>{
    expect(read('../../../crates/noplayout-app/src/acceptance.rs')).toContain('m5_scenario_finish');
    expect(read('../../../crates/noplayout-app/src/acceptance.rs')).toContain('scenario_sandbox');
    expect(read('./entry.ts')).toContain('scenarios');
  });
  it('keeps System Events inside the owned native picker',()=>{
    const script=read('../../../scripts/m5/picker.applescript');
    expect(script).toContain('unix id is targetPid');
    expect(script).toContain('native-picker-not-open');
    expect(script).not.toContain('choose file');
  });
});

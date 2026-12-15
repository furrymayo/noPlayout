import {expect,it} from 'vitest';
import {BEHAVIOUR_CASES,runBehaviours} from './behaviours';
it('enumerates every PLAN behaviour and refuses missing native delivery before any gesture',async()=>{
  expect(BEHAVIOUR_CASES).toEqual(['grid','safe-guides','lock-hide','font-warning','coded-locked','invalid-package','reference-not-exported']);
  expect((await runBehaviours()).status).toBe('blocked');
});

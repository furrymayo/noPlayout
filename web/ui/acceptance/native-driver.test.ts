import {expect,it} from 'vitest';
import {NATIVE_STEPS,NATIVE_CADENCE_MS} from './native-transfer';
it('compiles the six required native checkpoints and declares its no-hang cadence',()=>{
  expect(NATIVE_STEPS).toEqual(['before','cancel','folder','zip','exists','reveal']);
  expect(NATIVE_CADENCE_MS).toBe(1000);
});

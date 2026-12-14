// @vitest-environment happy-dom
import {describe,it,expect,vi} from 'vitest';
import { parseFrame, subscribeEditorEvents } from '../lib/events';
import { applyFrame, initialStore } from '../lib/store.svelte';
import type { EventFrame } from '../lib/types';
it('routes editor events separately without changing any playout slice; unsubscribe is exact',()=>{
  const listener=vi.fn(),stop=subscribeEditorEvents(listener),s=initialStore();
  const event={epoch:'a'.repeat(32),rev:1,kind:'editorLibrary',payload:{rows:[]}};
  expect(parseFrame(JSON.stringify(event))?.kind).toBe('editorLibrary');
  expect(applyFrame(event as EventFrame,undefined,s)).toBe('applied');expect(listener).toHaveBeenCalledOnce();expect(s.playout).toBeNull();expect(s.document).toBeNull();
  stop();applyFrame({...event,rev:2} as EventFrame,undefined,s);expect(listener).toHaveBeenCalledOnce();
});

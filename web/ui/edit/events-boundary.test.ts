import {expect,it,vi} from 'vitest';
import {notifyEditorEvent,subscribeEditorEvents} from '../lib/events';
import type {EventFrame} from '../lib/types';
it('rejects malformed editor payloads before notifying UI subscribers, with S1 events untouched',()=>{
  const listener=vi.fn(),stop=subscribeEditorEvents(listener),base={epoch:'a'.repeat(32),rev:1};
  for(const [kind,payload] of [['editorLibrary',{rows:null}],['editorLibrary',{rows:[{kind:'coded',id:4}]}],['editorDocument',{id:null,revision:2}],['editorPreview',{state:'running',leaseId:'lease'}],['variableChanged',{id:'variable'}]] as const)notifyEditorEvent({...base,kind,payload} as EventFrame);
  expect(listener).not.toHaveBeenCalled();
  notifyEditorEvent({...base,kind:'editorLibrary',payload:{rows:[]}});expect(listener).toHaveBeenCalledOnce();stop();
});

import {expect,it} from 'vitest';
import * as exports from './index';
it('exposes one canonical composition entry backed by the real panels and response adapter',()=>{
  const entry=(exports as unknown as {editorPanels?:Record<string,unknown>}).editorPanels;
  expect(entry).toBeDefined();
  for(const key of ['LibraryPane','DataFieldsPane','TimelinePane','CodedPane','ImportExportDialogs','FontImport','createLinkImpactService','formatLinkImpact']as const)expect(entry?.[key]).toBe(exports[key]);
});

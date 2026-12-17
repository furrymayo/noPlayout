// @vitest-environment happy-dom
import {afterEach,expect,it,vi}from 'vitest';
import {flushSync,mount,unmount}from 'svelte';
import Transfer from './ImportExportDialogs.svelte';
import type {EditorService}from '../../../shared/editor-ui';
import {importReport}from '../transfer/model';
let instance:ReturnType<typeof mount>;
afterEach(async()=>{if(instance)await unmount(instance);document.body.innerHTML='';});
it.each([false,true])('C2 package-author hint appears only with a non-importFailed issue (mixed=%s)',mixed=>{
 const issues=[{reasonCode:'importFailed',where:'Package',reason:"That change wasn't made. Try again."},...(mixed?[{reasonCode:'manifestSchema',where:'manifest.ograf.json',reason:'Manifest invalid',schemaPath:''}]:[])];
 instance=mount(Transfer,{target:document.body,props:{service:{}as EditorService,selection:{elementIds:[]},issues,onSelectionChange:vi.fn(),onLibraryChange:vi.fn()}});flushSync();
 expect(document.querySelector('[data-testid="u2-import-errors"]')).not.toBeNull();
 const hint='Most of these can only be fixed in the package itself. Copy the report and send it to whoever made the package.';
 expect(document.body.textContent?.includes(hint)).toBe(mixed);
});
it('N1/N2/N5 numbers Details paths against their actual row, names the manifest root and shows the next step',()=>{
 const issues=[{reasonCode:'main',where:'manifest.ograf.json',reason:'Main missing'}, {reasonCode:'schema',where:'manifest.ograf.json',reason:'Manifest invalid',schemaPath:''},{reasonCode:'type',where:'manifest.ograf.json',reason:'Wrong type',schemaPath:'/stepCount'}];
 instance=mount(Transfer,{target:document.body,props:{service:{}as EditorService,selection:{elementIds:[]},issues,onSelectionChange:vi.fn(),onLibraryChange:vi.fn()}});flushSync();
 const details=document.querySelector('[data-testid="u2-import-details"]')!;expect([...details.querySelectorAll('p')].map(p=>p.textContent)).toEqual(['2. (whole manifest)','3. /stepCount']);
 expect(document.body.textContent).toContain('Most of these can only be fixed in the package itself. Copy the report and send it to whoever made the package.');
 expect(document.querySelector('[data-testid="u2-import-issue-2"]')!.textContent).not.toContain('/stepCount');expect(importReport(issues)).toContain('Manifest invalid\n(whole manifest)');expect(importReport(issues)).toContain('Wrong type\n/stepCount');
});

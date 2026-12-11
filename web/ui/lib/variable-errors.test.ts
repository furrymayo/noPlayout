// @vitest-environment happy-dom
import { expect, it } from 'vitest';
import { ApiError } from './api.ts';
import { variableError, toastVariableError } from './variable-errors.ts';
import { resetUi, ui } from './ui.svelte.ts';
it('variable route refusals show local names without changing the wire error', () => {
  resetUi();
  const missing = new ApiError({route:'variablesAdd',status:404,title:'No show variable “home-score” in the open show.',kind:'notFound'});
  expect(toastVariableError(missing,'Home score')).toBe(true);
  expect(ui.toasts.at(-1)?.text).toBe('Home score was deleted.');
  expect(missing.title).toBe('No show variable “home-score” in the open show.');
  for (const title of ['That remote name is already used.','That remote name is reserved.']) {
    expect(variableError(new ApiError({route:'variablesUpdate',status:409,title,kind:'conflict'}),'Home score')).toBe('Show variables already has Home score.');
  }
  expect(variableError(new ApiError({route:'itemLinkPut',status:404,title:'Item gone.',kind:'notFound'}),'Home score')).toBeNull();
  resetUi();
});

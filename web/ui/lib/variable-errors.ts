// Operator-facing variable refusals use local names, never Companion's remote names.
import { ApiError } from './api.ts';
import { toast } from './ui.svelte.ts';
import { variablesW as W } from '../wording/variables.ts';
export function variableError(e: unknown, name: string): string | null {
  if (!(e instanceof ApiError) || !e.route.startsWith('variables')) return null;
  if (e.status === 404) return W.WAS_DELETED(name);
  if (e.status === 409 && [e.title, ...e.errors.map(f => f.message)].some(text =>
    text === 'That remote name is already used.' || text === 'That remote name is reserved.')) return W.NAME_USED(name);
  return null;
}
export function toastVariableError(e: unknown, name: string): boolean {
  const message = variableError(e, name);
  if (!message) return false;
  toast(message, { tone: 'error' });
  return true;
}

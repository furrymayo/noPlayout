import { ROUTES, fillPath } from '../lib/routes.ts';
import type { VariableView } from '../lib/types.ts';
import { variablesW as W } from '../wording/variables.ts';
export function variableRequests(base: string, v: VariableView) {
  const origin = base.replace(/\/api$/, '');
  function row(key: 'variablesSet' | 'variablesAdd' | 'variablesStart' | 'variablesStop', does: string, body?: unknown) {
    const r = ROUTES[key], path = fillPath(r.path, { remoteName: v.remoteName });
    const suffix = body === undefined ? '' : ` ${JSON.stringify(body)}`;
    return { does, request: `${r.method} ${path}${suffix}`, copy: `${r.method} ${origin}${path}${suffix}` };
  }
  const set = row('variablesSet', W.SET_BUTTON, { value: v.type === 'clock' ? v.display : v.value });
  if (v.type === 'clock') return [row('variablesStart', W.START), row('variablesStop', W.STOP), set];
  return v.type === 'number' ? [set, row('variablesAdd', '+1', { by: 1 })] : [set];
}

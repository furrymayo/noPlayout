import { afterEach, expect, it, vi } from 'vitest';
import { addVariable, configureApi, createVariable, deleteItemLink, deleteVariable, getVariables, putHiddenActions, putItemLink, resetAllVariables, resetApi, resetVariable, setVariable, startVariable, stopVariable, updateVariable } from './api.ts';
import { parseFrame } from './events.ts';
import * as wire from './__fixtures__/engine-wire.ts';

afterEach(resetApi);
it('S1 thin clients send every frozen route, encode field keys once, and preserve typed responses', async () => {
  const requests: { path: string; method: string; body: unknown }[] = [];
  const replies = [wire.variables, wire.variableCreate, wire.variablePatch, wire.variableSet, wire.variableAdd,
    wire.variableStart, wire.variableStop, wire.variableReset, wire.variablesResetAll, wire.variableDelete, {}, {}, {}];
  configureApi({ origin: () => 'http://localhost', fetch: vi.fn(async (url, init) => {
    requests.push({ path: new URL(String(url)).pathname, method: init!.method!, body: init?.body ? JSON.parse(String(init.body)) : null });
    return new Response(JSON.stringify(replies[requests.length - 1]), { headers: { 'content-type': 'application/json' } });
  }) });
  expect((await getVariables()).body).toEqual(wire.variables);
  await createVariable({ name: 'Score', type: 'number', start: 0 });
  await updateVariable('score', { name: 'Home score' });
  await setVariable('game', { ms: 463000 });
  expect((await addVariable('score', 3)).body.clamped).toBe(true);
  await startVariable('game'); await stopVariable('game'); await resetVariable('game', 1);
  await resetAllVariables(); await deleteVariable('score');
  await putItemLink('item', 'score/home%', { variableId: wire.variableCreate.id });
  await deleteItemLink('item', 'score/home%'); await putHiddenActions('item', { actionIds: ['start'] });
  expect(requests).toEqual([
    { path: '/api/v1/variables', method: 'GET', body: null },
    { path: '/api/v1/variables', method: 'POST', body: { name: 'Score', type: 'number', start: 0 } },
    { path: '/api/v1/variables/score', method: 'PATCH', body: { name: 'Home score' } },
    { path: '/api/v1/variables/game/set', method: 'POST', body: { value: { ms: 463000 } } },
    { path: '/api/v1/variables/score/add', method: 'POST', body: { by: 3 } },
    { path: '/api/v1/variables/game/start', method: 'POST', body: null },
    { path: '/api/v1/variables/game/stop', method: 'POST', body: null },
    { path: '/api/v1/variables/game/reset', method: 'POST', body: { to: 1 } },
    { path: '/api/v1/variables/reset-all', method: 'POST', body: null },
    { path: '/api/v1/variables/score', method: 'DELETE', body: null },
    { path: '/api/v1/rundown/items/item/links/score%2Fhome%25', method: 'PUT', body: { variableId: wire.variableCreate.id } },
    { path: '/api/v1/rundown/items/item/links/score%2Fhome%25', method: 'DELETE', body: null },
    { path: '/api/v1/rundown/items/item/hidden-actions', method: 'PUT', body: { actionIds: ['start'] } },
  ]);
});
it.each(['variableChanged', 'variableDeleted', 'variables'])('the event parser accepts the S1 %s kind', kind => {
  expect(parseFrame(JSON.stringify({ epoch: 'a'.repeat(32), rev: 1, kind, payload: {} }))?.kind).toBe(kind);
});

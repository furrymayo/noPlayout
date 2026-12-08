import { expect, it } from 'vitest';
import { variableRequests } from './variable-requests.ts';
import * as wire from '../lib/__fixtures__/engine-wire.ts';

it('number requests retain the remote name after rename and use frozen set/add routes', () => {
  const rows = variableRequests('/api', { ...wire.variableCreate, name: 'Renamed score', remoteName: 'home-score', value: 44 });
  expect(rows.map(r => r.request)).toEqual([
    'POST /api/v1/variables/home-score/set {"value":44}',
    'POST /api/v1/variables/home-score/add {"by":1}',
  ]);
  expect(rows.map(r => r.copy)).toEqual(rows.map(r => r.request));
});
it('clock requests are explicit start/stop and set the example clock display', () => {
  const rows = variableRequests('/api', { ...wire.variableStart, remoteName: 'shot-clock', display: '18.0' });
  expect(rows.map(r => r.request)).toEqual([
    'POST /api/v1/variables/shot-clock/start',
    'POST /api/v1/variables/shot-clock/stop',
    'POST /api/v1/variables/shot-clock/set {"value":"18.0"}',
  ]);
});
it('text and Yes/No have only a set request with the typed value', () => {
  for (const v of wire.variables.variables.filter(v => v.type === 'text' || v.type === 'yesNo')) {
    const rows = variableRequests('/api', v);
    expect(rows).toHaveLength(1);
    expect(rows[0]!.request).toBe(`POST /api/v1/variables/${v.remoteName}/set ${JSON.stringify({value:v.value})}`);
  }
});

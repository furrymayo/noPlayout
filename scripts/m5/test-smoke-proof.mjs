import {test} from 'node:test';
import assert from 'node:assert/strict';
import {allowRequest,verifyAuthoring} from '../../tests/third-party/ograf-server/smoke-proof.mjs';
test('stock renderer logo alone may load online; arbitrary package egress still fails',()=>{
  const origin='http://localhost:4567';
  assert(allowRequest('https://ograf.ebu.io/docs/logo/ograf-logo-colour.svg','image',origin));
  assert(allowRequest('https://ograf.ebu.io/docs/logo/ograf-logo-colour.svg?t=1797315037','image',origin));
  assert(!allowRequest('https://ograf.ebu.io/docs/logo/ograf-logo-colour.svg','script',origin));
  for(const url of ['https://example.invalid/a.svg','https://ograf.ebu.io/a.svg','https://ograf.ebu.io/docs/logo/ograf-logo-colour.svg?x=1','https://ograf.ebu.io:444/docs/logo/ograf-logo-colour.svg'])assert(!allowRequest(url,'image',origin));
  assert(allowRequest(origin+'/graphic.mjs','script',origin));
});
test('API label alone cannot qualify a fabricated F7 receipt',()=>{
  assert.throws(()=>verifyAuthoring({fixture:'M5-F7',authoringEvidence:'real-edit-api'}));
  assert.throws(()=>verifyAuthoring({fixture:'M5-F7',authoringEvidence:'synthetic'}));
});

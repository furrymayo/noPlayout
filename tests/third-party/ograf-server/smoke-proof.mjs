import assert from 'node:assert/strict';
// The stock pinned renderer's online indicator, not an exported graphic dependency.
// A real request must succeed; no fake SVG/response or console-error exemption.
export function stockLogo(value){
  const url=new URL(value);
  return url.origin==='https://ograf.ebu.io'&&url.pathname==='/docs/logo/ograf-logo-colour.svg'&&
    (!url.search||(url.searchParams.size===1&&url.searchParams.has('t')&&/^\d{1,16}$/.test(url.searchParams.get('t'))));
}
export function allowRequest(value,kind,origin){
  const url=new URL(value);
  return url.origin===origin||['data:','blob:'].includes(url.protocol)||
    (kind==='image'&&stockLogo(value));
}
export function verifyAuthoring(expected){
  assert.equal(expected.fixture,'M5-F7');
  if(expected.authoringEvidence==='real-tauri-controls')return;
  assert.equal(expected.authoringEvidence,'real-edit-api','real UI or real Edit API authoring required');
  assert.equal(expected.schemaValidated,true);
  for(const op of ['documentCreate','previewLoad','documentSave','exportPrepare','artifactDownload','schemaReimport'])assert(expected.operations?.includes(op),'missing actual Edit operation: '+op);
  assert.match(expected.sourceHead,/^[0-9a-f]{40}$/);
  assert.deepEqual(expected.stages.map(s=>s.name),['empty','load','play','step','update','action','stop','clear']);
  const ids=new Set();
  for(const stage of expected.stages){
    const p=stage.captureIdentity;
    assert(p?.clean===true&&p.sourceKind==='designed'&&p.mediaType==='image/png','real clean CEF PNG required');
    assert.match(p.hash,/^[0-9a-f]{64}$/);assert(p.captureId&&!ids.has(p.captureId),'fresh independent capture required');ids.add(p.captureId);
    assert.deepEqual(p.raster,{width:1920,height:1080,frameRate:{numerator:60000,denominator:1001}});
  }
}

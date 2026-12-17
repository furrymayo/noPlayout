// Acceptance read-back uses the frozen GDD projection, not a second compiler.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFileSync} from 'node:fs';
import {pathToFileURL} from 'node:url';
import {gddSchema} from '../../web/shared/designed.ts';
export function verifyReadback(payload,fixture){
  assert.match(fixture,/^(?:F[1-7]|F4-linked|behaviours)$/);
  const {manifest,documentText,inventory}=payload;
  const document=JSON.parse(documentText);
  assert.equal(manifest.v_noplayout_designed.documentFile,'noplayout.designed.json');
  assert.equal(manifest.v_noplayout_designed.documentHash,createHash('sha256').update(documentText).digest('hex'));
  assert(inventory.includes(manifest.main)&&inventory.includes('noplayout.designed.json'));
  assert.equal(document.editor,undefined,'editor presentation/reference state leaked');
  assert.equal(document.variables,undefined);assert.equal(document.links,undefined);
  if(fixture==='behaviours'){
    assert.deepEqual(document.assets,{},'reference-only image must not become a public graphic asset');
    assert.deepEqual(inventory.filter(p=>p.endsWith('.png')),['thumbnail.png'],'reference image bytes leaked');
  }
  const projected=gddSchema(document);
  assert.deepEqual(manifest.schema,projected,'exported field schema differs from the canonical projection');
  if(fixture==='F5'){
    const expected={text:'Player Name',number:500,boolean:false,colour:'#00ffff',choice:'option1',list:['']};
    assert.deepEqual(document.fields.map(f=>f.id).sort(),['boolean','choice','colour','image','list','number','text']);
    for(const field of document.fields){
      assert.equal(field.kind,field.id);
      assert(document.elements.some(e=>Object.values(e.bindings).some(b=>b.fieldId===field.id)),'field has no property binding: '+field.id);
      if(field.kind==='image'){
        assert.match(field.default,/^[0-9a-f]{64}$/);
        const path=`assets/${field.default}.${document.assets[field.default].extension}`;
        assert(inventory.includes(path),'image default asset missing');
        assert.equal(manifest.schema.properties.image.default,path);
      }else assert.deepEqual(field.default,expected[field.id]);
    }
  }
  if(fixture==='F2'){
    const shrink=document.elements.find(e=>e.kind==='text'&&e.properties.text==='1234567890123456789012345678901234567890');
    assert(shrink,'40-character shrink fixture missing');assert.equal(shrink.transform.width,519.5);
    assert.equal(shrink.properties.style.shrinkToFit,true);assert.equal(shrink.properties.style.fontSize,50);
    assert.equal(shrink.properties.style.font.hash,'86577cb32f8abe3673db53ca0f4221e6856751a4f6730c867e00f720f8bb1fc5');
  }
  if(fixture==='F4-linked'){
    const clock=document.elements.find(e=>e.kind==='clock'&&e.properties.valueField==='clockValueSeconds');
    assert(clock,'linked clock dedicated Value field missing');
    assert.equal(clock.properties.source,'data');assert.equal(clock.properties.valueUnit,'s');
    const field=document.fields.find(f=>f.id==='clockValueSeconds');
    assert(field,'linked clock Number field missing');assert.equal(field.kind,'number');assert.equal(field.default,65);
  }
  return {verdict:'PASS',fixture,checkedFields:document.fields.length,evidence:'export-schema-readback-only, not pixels'};
}
if(process.argv[1]&&import.meta.url===pathToFileURL(process.argv[1]).href){
  try{console.log(JSON.stringify(verifyReadback(JSON.parse(readFileSync(0,'utf8')),process.argv[2])));}
  catch(error){console.error('M5 export read-back FAIL: '+String(error));process.exitCode=1;}
}

// Synthetic read-back controls, not editor-authored fixtures or rendering evidence.
import {test} from 'node:test';
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {gddSchema} from '../../web/shared/designed.ts';
import {verifyReadback} from './export-check.mjs';
const hash='a'.repeat(64);
function payload(){
  const fields=[{id:'text',kind:'text',multiline:false,default:'Player Name'},
    {id:'number',kind:'number',default:500},{id:'boolean',kind:'boolean',default:false},
    {id:'colour',kind:'colour',default:'#00ffff'},
    {id:'choice',kind:'choice',choices:[{value:'option1',label:'1'}],default:'option1'},
    {id:'list',kind:'list',items:{kind:'text',multiline:false},default:['']},
    {id:'image',kind:'image',default:hash}].map(f=>({...f,label:f.id,required:false}));
  const document={id:'synthetic',fields,assets:{[hash]:{extension:'png'}},elements:fields.map(f=>({bindings:{text:{fieldId:f.id}}}))};
  const documentText=JSON.stringify(document);
  const manifest={main:'graphic.mjs',schema:gddSchema(document),v_noplayout_designed:{documentFile:'noplayout.designed.json',documentHash:createHash('sha256').update(documentText).digest('hex')}};
  return {documentText,manifest,inventory:['graphic.mjs','noplayout.designed.json',`assets/${hash}.png`]};
}
test('reads all seven kinds, exact defaults, GDD types, bindings and portable image',()=>{
  assert.equal(verifyReadback(payload(),'F5').checkedFields,7);
});
test('each field independently rejects wrong type/default/GDD projection',()=>{
  for(const key of ['text','number','boolean','colour','choice','list','image']){
    for(const name of ['type','default','gddType']){
      const p=payload();p.manifest.schema.properties[key][name]='wrong';
      assert.throws(()=>verifyReadback(p,'F5'));
    }
  }
});
test('rejects stale document identity, missing module and editor-only data',()=>{
  const p=payload();p.manifest.v_noplayout_designed.documentHash='0'.repeat(64);assert.throws(()=>verifyReadback(p,'F5'));
  const missing=payload();missing.inventory=[];assert.throws(()=>verifyReadback(missing,'F5'));
  const editor=payload();const d=JSON.parse(editor.documentText);d.editor={referenceImage:{hash}};editor.documentText=JSON.stringify(d);assert.throws(()=>verifyReadback(editor,'F5'));
});
test('linked F4 read-back accepts seconds and rejects wrong units or missing dedicated reference',()=>{
  const p=payload();
  const d=JSON.parse(p.documentText);
  d.fields=[{id:'clockValueSeconds',kind:'number',label:'Clock',required:false,default:65}];
  d.elements=[{kind:'clock',bindings:{},properties:{source:'data',valueField:'clockValueSeconds',valueUnit:'s'}}];
  const refresh=()=>{
    p.documentText=JSON.stringify(d);p.manifest.schema=gddSchema(d);
    p.manifest.v_noplayout_designed.documentHash=createHash('sha256').update(p.documentText).digest('hex');
  };
  refresh();assert.equal(verifyReadback(p,'F4-linked').verdict,'PASS');
  d.elements[0].properties.valueUnit='ms';refresh();assert.throws(()=>verifyReadback(p,'F4-linked'));
  d.elements[0].properties.valueUnit='s';delete d.elements[0].properties.valueField;refresh();assert.throws(()=>verifyReadback(p,'F4-linked'));
});

import {describe,expect,it} from 'vitest';
import example from '../../../../fixtures/designed/contract-example/document.json';
import type {Document} from '../../../shared/designed';
import {formatLinkImpact} from '../fields/links';
const use={fieldId:'headline',fieldLabel:'Headline',itemId:'item',itemName:'Scorebug',takeId:10,variableId:'var',variableName:'Home score'};
describe('U2 machine break code wording (no link resolver)',()=>{
  it.each([
    ['id',undefined,'the id changes'],
    ['deleted',undefined,'the field is deleted'],
    ['kind','identity',"its format doesn't fit a Text field"],
    ['choices','Double bonus','no choice matches "Double bonus"'],
  ]as const)('renders %s as Usopp words, never an engine sentence', (control,detail,reason)=>{
    const result=formatLinkImpact([use],[{...use,control,detail}],example as Document);
    expect(result.breaks[0].reason).toBe(reason);expect(result.uses).toEqual([use]);
  });
  it('uses List and incompatibility subjects supplied as machine facts without computing compatibility',()=>{
    const document=structuredClone(example)as Document;document.fields[0]={id:'headline',label:'Headline',required:false,kind:'list',items:{kind:'text',multiline:false},default:[]};
    expect(formatLinkImpact([use],[{...use,control:'kind'}],document).breaks[0].reason).toBe("a List field can't be linked");
    document.fields[0]={id:'headline',label:'Headline',required:false,kind:'boolean',default:false};
    expect(formatLinkImpact([use],[{...use,control:'kind',incompatibleSubject:'number'}],document).breaks[0].reason).toBe("a number can't feed a Yes/No field");
  });
  it.each(['colour','image'] as const)('describes a retyped %s as Text for S1 link wording',kind=>{
    const document=structuredClone(example)as Document;document.fields[0]={id:'headline',label:'Headline',required:false,kind,default:kind==='colour'?'#ffffff':Object.keys(document.assets)[0]};
    expect(formatLinkImpact([use],[{...use,control:'kind',detail:'identity'}],document).breaks[0].reason).toBe("its format doesn't fit a Text field");
  });
  it('rejects unknown break codes and missing choice detail instead of displaying arbitrary machine text',()=>{
    expect(()=>formatLinkImpact([use],[{...use,control:'unknown' as never,detail:'/private/raw'}],example as Document)).toThrow();
    expect(()=>formatLinkImpact([use],[{...use,control:'choices'}],example as Document)).toThrow();
    expect(()=>formatLinkImpact([use],[{...use,control:'kind',incompatibleSubject:'toString' as never}],example as Document)).toThrow();
  });
});

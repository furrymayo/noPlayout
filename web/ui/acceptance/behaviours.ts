// Compiled real-control behaviour scenario. No store/reducer/API fixture mutation.
import {locate} from './driver';
import {start,finish,execute,type RecordedAction,type Execution,type PickerPath} from './scenarios';
import {panels as W} from '../wording/edit-panels';
export const BEHAVIOUR_CASES=['grid','safe-guides','lock-hide','font-warning','coded-locked','invalid-package','reference-not-exported'] as const;
type Picker=(target:string,asset:string)=>Promise<PickerPath|void>;
const click=(target:string):RecordedAction=>({kind:'click',target});
const input=(target:string,value:string):RecordedAction=>({kind:'input',target,value});
export async function runBehaviours(picker?:Picker):Promise<Execution>{
  const result:Execution={status:'blocked',reason:'native behaviour picker delivery required',actions:[]};
  if(!picker)return result;
  let current:string='grid';
  const ensure=(ok:unknown,message:string)=>{if(!ok)throw new Error(message);};
  const one=(target:string)=>{const found=locate(target);ensure(found.length===1,'missing/ambiguous '+target);return found[0];};
  const go=async(actions:RecordedAction[])=>{const part=await execute(actions,picker);result.actions.push(...part.actions);ensure(part.status==='passed',part.reason??'control sequence failed');};
  const wait=async(check:()=>boolean)=>{const deadline=performance.now()+5000;while(!check()&&performance.now()<deadline)await new Promise(r=>setTimeout(r,20));ensure(check(),'visible outcome did not arrive');};
  const toggle=async(target:string,value:boolean)=>{if(one(target).getAttribute('aria-pressed')!==String(value))await go([click(target)]);ensure(one(target).getAttribute('aria-pressed')===String(value),'toggle outcome differs');};
  try{
    await go([...start('behaviours'),click('add-rectangle'),input('property-x','201'),input('property-y','201'),input('property-width','100'),input('property-height','100'),input('zoom','1')]);
    const buttons=locate('elements::element-',true);ensure(buttons.length===1,'one authored rectangle required');
    const id=buttons[0].dataset.testid!.slice('element-'.length);
    await toggle('safe-toggle',false);await toggle('grid-toggle',true);
    await go([{kind:'drag',target:'edit-canvas',from:[250/1920,250/1080],to:[263/1920,263/1080]},
      {kind:'expectValue',target:'property-x',value:String(Math.round((201+13)/10)*10)},
      {kind:'expectValue',target:'property-y',value:String(Math.round((201+13)/10)*10)}]);
    current='safe-guides';await toggle('grid-toggle',false);await toggle('safe-toggle',true);
    await go([input('property-x','201'),input('property-y','201'),{kind:'drag',target:'edit-canvas',from:[250/1920,250/1080],to:[244/1920,160/1080]},
      {kind:'expectValue',target:'property-x',value:String(1920*.1)},{kind:'expectValue',target:'property-y',value:String(1080*.1)}]);
    current='lock-hide';await go([click('lock-'+id)]);
    ensure(one('property-x').matches(':disabled'),'locked design property remained editable');
    await go([click('lock-'+id),click('eye-'+id)]);
    ensure(locate('canvas-selection').length===0,'hidden element still has a canvas selection');
    await go([click('eye-'+id),click('add-text')]);
    current='font-warning';await go([click('property-import-font'),{kind:'picker',target:'import-font-file-button',asset:'forbidden-font'},
      {kind:'check',target:'import-font-permission',checked:true},click('import-font-confirm'),{kind:'expect',target:'import-font-error',text:W.fontNotEmbeddable},click('import-font-cancel'),click('edit-save')]);
    await wait(()=>{const select=locate('editor-graphic')[0];return select instanceof HTMLSelectElement&&select.value!=='';});
    const original=(one('editor-graphic') as HTMLSelectElement).value;
    current='coded-locked';await go([{kind:'picker',target:'u2-import-zip-button',asset:'coded-package'}]);
    let coded:HTMLOptionElement[]=[];
    await wait(()=>{coded=[...(one('editor-graphic') as HTMLSelectElement).options].filter(o=>o.textContent?.endsWith(' · Coded'));return coded.length===1;});
    await go([input('editor-graphic',coded[0].value),{kind:'expect',target:'u2-coded-banner',text:W.codedBanner}]);
    ensure(locate('properties').length===0&&locate('edit-canvas').length===0,'coded graphic exposes design controls');
    await go([input('editor-graphic',original)]);
    current='invalid-package';await go([{kind:'picker',target:'u2-import-zip-button',asset:'invalid-package'},
      {kind:'expect',target:'u2-import-errors',text:W.importTitle},{kind:'expect',target:'u2-import-issue-0',text:': '},click('u2-import-close')]);
    current='reference-not-exported';await toggle('reference-toggle',true);
    await go([{kind:'picker',target:'reference-file-button',asset:'reference'},{kind:'expect',target:'canvas-reference',text:''},...finish]);
    // The controller separately opens the produced ZIP and rejects leaked reference/editor state.
    result.status='passed';delete result.reason;
  }catch(error){result.status='failed';result.reason=current+': '+String(error);}
  return result;
}

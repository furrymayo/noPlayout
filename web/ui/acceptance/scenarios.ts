// Recorded DOM-control sequences, never document/API authoring. U1/U2 selector provenance:
// U1 3db9306 + resumed shell, U2 d58393d. Real runs remain integration evidence, not these tests.
import { locate, run, type Action, type Row } from './driver.ts';
export type RecordedAction = Action
  | {kind:'disclose';target:string}
  | {kind:'rememberOption';target:string;label:string;as:string}
  | {kind:'rememberLast';target:string;as:string}
  | {kind:'picker';target:string;asset:'image-a'|'image-b'|'reference'|'reference-video'|'forbidden-font'|'invalid-package'|'coded-package'|'native-destination';createdAs?:string};
const click=(target:string):Action=>({kind:'click',target});
const input=(target:string,value:string):Action=>({kind:'input',target,value});
const expect=(target:string,text:string):RecordedAction=>({kind:'expect',target,text});
const open=(target:string):RecordedAction=>({kind:'disclose',target});
export const start=(id:string):RecordedAction[]=>[click('mode-edit'),click('u2-library-new'),input('u2-library-name','M5-'+id),click('u2-library-confirm')];
export const finish:RecordedAction[]=[click('edit-save'),click('edit-export'),
  {...input('u2-export-name','M5-fixture'),scope:'u2-export-dialog'},
  {...click('u2-export-prepare'),scope:'u2-export-dialog'},
  {kind:'check',target:'u2-export-zip',checked:true,scope:'u2-export-dialog'},
  {kind:'picker',target:'u2-export-dialog::u2-export-download',asset:'native-destination'},
  {kind:'expect',target:'u2-export-download',scope:'u2-export-dialog',text:''}];
const prop=(name:string,value:string)=>input('property-'+name,value);
const element=(kind:string,name:string):RecordedAction[]=>kind==='image'?[{kind:'picker',target:'add-image',asset:'image-a',createdAs:name}]:[click('add-'+kind),{kind:'rememberLast',target:'element-',as:name}];
const field=(kind:string,id:string,value?:string):RecordedAction[]=>[
  input('u2-field-new-kind',kind),click('u2-field-add'),{kind:'rememberLast',target:'u2-field-select-',as:'newField'},click('$newField'),
  open('u2-field-advanced'),input('u2-field-id',id),input('u2-field-label',id),
  ...(kind==='list'?[click('u2-field-default-add')]:[]),...(kind==='choice'?[click('u2-choice-add')]:[]),
  ...(value===undefined?[]:[input('u2-field-default',value)]),click('u2-field-apply'),
];
const bind=(property:string,id:string):RecordedAction[]=>[click('bind-'+property),input('binding-'+property,id)];
const text=(name:string,value:string,x:string,y:string):RecordedAction[]=>[
  ...element('text',name),prop('text',value),prop('x',x),prop('y',y),prop('width','480'),prop('height','100'),
];

const segmentIds:RecordedAction[]=[{kind:'rememberOption',target:'u2-action-segment',label:'In',as:'in'},{kind:'rememberOption',target:'u2-action-segment',label:'Step 1',as:'step1'},{kind:'rememberOption',target:'u2-action-segment',label:'Step 2',as:'step2'},{kind:'rememberOption',target:'u2-action-segment',label:'Out',as:'out'}];
export const f6Points=Object.freeze(['in','step1','step2','out'].flatMap(segment=>[0,250,500,750,1000].map(timeMs=>Object.freeze({segment,timeMs,name:`${segment}-${timeMs}`}))));
function keyframes(elementName:string,easing:string):RecordedAction[]{return [
  input('u2-track-element','$'+elementName),input('u2-track-property','x'),click('u2-track-add'),
  input('u2-key-value','0'),input('u2-key-easing',easing),click('u2-key-apply'),
  input('u2-scrub','1000'),expect('u2-time','1000'),click('u2-key-add'),
  input('u2-key-value','700'),click('u2-key-apply'),
];}
function opacityKeys(elementName:string,from:string,to:string):RecordedAction[]{return [
  input('u2-track-element','$'+elementName),input('u2-track-property','opacity'),click('u2-track-add'),
  input('u2-key-value',from),input('u2-key-easing','linear'),click('u2-key-apply'),
  input('u2-scrub','1000'),expect('u2-time','1000'),click('u2-key-add'),input('u2-key-value',to),click('u2-key-apply'),
];}
export const scenarios:Readonly<Record<'F1'|'F2'|'F3'|'F4'|'F5'|'F6'|'F7',readonly RecordedAction[]>>={
  F1:[...start('F1'),...element('rectangle','flat'),prop('x','600'),prop('y','200'),prop('fillColour','#204060'),
    ...element('rectangle','gradient'),prop('x','600'),prop('y','350'),input('fill-kind','linear'),input('gradient-angle','45'),input('gradient-colour-0','#ff0000'),input('gradient-colour-1','#0000ff'),
    ...element('rectangle','border'),prop('x','600'),prop('y','500'),prop('borderWidth','8'),prop('radius','32'),prop('borderColour','#00ff00'),
    ...element('group','mask'),prop('x','650'),prop('y','200'),prop('width','200'),open('properties-advanced'),prop('mask','rectangle'),click('element-$flat'),input('parent-$flat','$mask'),...finish],
  F2:[...start('F2'),...text('left','Player Name','600','200'),prop('tracking','4'),prop('align','left'),
    ...text('center','Center Text','600','350'),prop('align','center'),...text('right','Right Text','600','500'),prop('align','right'),
    ...text('shrink','1234567890123456789012345678901234567890','600','650'),
    // Reviewed bundled Barlow TTF; twenty digits at 50px sum to 519.5px (hmtx/em).
    input('property-font','86577cb32f8abe3673db53ca0f4221e6856751a4f6730c867e00f720f8bb1fc5'),
    prop('fontSize','50'),prop('fontWeight','600'),prop('tracking','0'),prop('width','519.5'),
    {kind:'check',target:'property-shrinkToFit',checked:true},{kind:'expectChecked',target:'property-shrinkToFit',checked:true},
    {kind:'expectValue',target:'property-width',value:'519.5'},open('properties-advanced'),prop('overflow','ellipsis'),...finish],
  F3:[...start('F3'),...element('image','contain'),prop('x','600'),prop('fit','contain'),
    ...element('image','cover'),prop('x','1050'),prop('fit','cover'),...element('image','stretch'),prop('x','600'),prop('y','400'),prop('fit','stretch'),
    ...element('image','live'),prop('x','1050'),prop('y','400'),...field('image','image'),...bind('assetHash','image'),...finish],
  F4:[...start('F4'),...element('clock','up'),prop('x','600'),prop('y','200'),prop('direction','up'),prop('valueMs','0'),click('property-running'),
    ...element('clock','down'),prop('x','600'),prop('y','350'),prop('direction','down'),prop('valueMs','120000'),click('property-running'),
    ...element('clock','tenths'),prop('x','600'),prop('y','500'),prop('display','ss.t'),prop('valueMs','120000'),click('property-running'),
    ...element('clock','data'),prop('x','600'),prop('y','650'),input('clock-source','data'),...field('number','clockValueMs','65000'),...bind('valueMs','clockValueMs'),input('u2-duration','65000'),click('u2-duration-apply'),...finish],
  F5:[...start('F5'),...element('image','imageElement'),prop('x','600'),prop('y','500'),...field('text','text','Player Name'),...text('textElement','Text','600','200'),...bind('text','text'),
    ...field('number','number','500'),...bind('width','number'),...field('boolean','boolean'),...bind('shrinkToFit','boolean'),
    ...field('colour','colour','#00ffff'),...bind('colour','colour'),...field('choice','choice'),...text('choiceText','Choice','600','400'),...bind('text','choice'),
    ...field('list','list'),...text('listText','List','600','600'),...bind('text','list:0'),...field('image','image'),click('element-$imageElement'),...bind('assetHash','image'),...finish],
  F6:[...start('F6'),...element('rectangle','a'),prop('x','0'),prop('y','200'),...element('rectangle','b'),prop('x','0'),prop('y','400'),
    ...field('text','message','Before'),...text('messageText','Before','600','600'),...bind('text','message'),click('u2-step-add'),click('u2-step-add'),open('u2-actions'),...segmentIds,
    ...(['in','step1','step2','out'].flatMap((s):RecordedAction[]=>[click('u2-segment-select-$'+s),input('u2-duration','1000'),click('u2-duration-apply'),...keyframes('a','ease-in'),...keyframes('b','ease-out')])),
    click('u2-key-select-1-0'),input('u2-key-easing','cubic-bezier'),open('u2-key-advanced'),input('u2-key-curve-0','0.25'),input('u2-key-curve-1','0.1'),input('u2-key-curve-2','0.25'),input('u2-key-curve-3','1'),click('u2-key-apply'),
    open('u2-update'),input('u2-update-field','message'),input('u2-update-segment','$step1'),input('u2-update-duration','300'),
    input('u2-update-track-element','$messageText'),input('u2-update-track-property','text'),click('u2-update-track-add'),
    input('u2-update-key-value','After'),open('u2-update-key-advanced'),input('u2-update-key-time','300'),click('u2-update-key-apply'),
    click('u2-update-key-add'),click('u2-update-apply'),
    click('u2-action-add'),input('u2-action-name','Jump to Step 2'),input('u2-action-kind','jumpToSegment'),input('u2-action-segment','$step2'),click('u2-action-apply'),
    click('u2-action-add'),input('u2-action-name','Set message'),input('u2-action-kind','setField'),input('u2-action-field','message'),input('u2-action-value','After'),click('u2-action-apply'),
    ...f6Points.flatMap((p):RecordedAction[]=>[click('u2-segment-select-$'+p.segment),input('u2-scrub',String(p.timeMs)),expect('u2-time',String(p.timeMs))]),...finish],
  F7:[...start('F7'),...element('rectangle','bar'),prop('x','600'),prop('y','800'),prop('width','1100'),prop('height','180'),prop('fillColour','#204060'),
    prop('opacity','0'),...field('text','name','Player Name'),...text('nameText','Player Name','650','820'),prop('opacity','0'),...bind('text','name'),
    ...field('text','role','Player Role'),...text('roleText','Player Role','650','900'),prop('opacity','0'),...bind('text','role'),click('u2-step-add'),
    open('u2-actions'),...(['In','Step 1','Out'].map((label):RecordedAction=>({kind:'rememberOption',target:'u2-action-segment',label,as:label==='In'?'in':label==='Out'?'out':'step1'}))),
    ...(['in','out'].flatMap((segment):RecordedAction[]=>[click('u2-segment-select-$'+segment),input('u2-duration','1000'),click('u2-duration-apply'),...['bar','nameText','roleText'].flatMap(id=>opacityKeys(id,segment==='in'?'0':'1',segment==='in'?'1':'0'))])),
    click('u2-segment-select-$step1'),...keyframes('nameText','ease-out'),
    click('u2-action-add'),input('u2-action-name','Change role'),input('u2-action-kind','setField'),input('u2-action-field','role'),input('u2-action-value','Updated Role'),click('u2-action-apply'),...finish],
};
export const f4Linked = {
  valueUnit: 's' as const,
  fieldId: 'clockValueSeconds',
  format: 'seconds',
  // U1 Properties.svelte: the Number binding writes the dedicated valueField.
  author(selectors: { valueField: string; valueUnit: string } = {valueField:'binding-valueMs',valueUnit:'clock-value-unit'}): readonly RecordedAction[] {
    return [...start('F4-linked'), ...element('clock','linked'),input('clock-source','data'),
      ...field('number','clockValueSeconds','65'),click('bind-valueMs'),input(selectors.valueField,'clockValueSeconds'),
      input(selectors.valueUnit,'s'),...finish];
  },
  // Playback setup occurs ONLY after real authoring+export. No document mutation here.
  playback(itemId: string, variableId: string, remoteName: string) {
    const variable='/api/v1/variables/'+encodeURIComponent(remoteName);
    return [
      {method:'PUT',route:'/api/v1/rundown/items/'+encodeURIComponent(itemId)+'/links/clockValueSeconds',body:{variableId,format:'seconds'}},
      {method:'POST',route:variable+'/set',body:{value:65}},
      {method:'POST',route:variable+'/start',body:{}},
      {observe:'every displayed-second boundary',bound:'100ms + one nominal frame'},
      {method:'POST',route:variable+'/stop',body:{}},
      {observe:'stop',bound:'100ms + one nominal frame'},
      {method:'POST',route:variable+'/set',body:{value:10}},
      {observe:'set',bound:'100ms + one nominal frame'},
      {method:'POST',route:variable+'/start',body:{}},
      {observe:'start',bound:'100ms + one nominal frame'},
      {transport:'out',itemId}, {waitOffAirMs:2100}, {transport:'take',itemId},
      {observe:'current variable after re-take',bound:'100ms + one nominal frame'},
    ] as const;
  },
};
export interface PickerPath {path:'system-events'|'manual';requestId:number}
export interface Execution {status:'passed'|'failed'|'blocked';reason?:string;actions:{action:RecordedAction;rows:Row[];pickerPath?:PickerPath}[]}
export async function execute(actions:readonly RecordedAction[],picker?:(target:string,asset:string)=>Promise<PickerPath|void>):Promise<Execution>{
  const variables:Record<string,string>={};const evidence:Execution={status:'passed',actions:[]};
  function expand(value:string){return value.replace(/\$([A-Za-z][A-Za-z0-9]*)/g,(_,key:string)=>{if(!(key in variables))throw new Error('unresolved control identity '+key);return variables[key];});}
  try{
    for(const original of actions){
      const action={...original,target:expand(original.target)};
      if(action.kind==='disclose'){
        const matches=locate(action.target).filter((e):e is HTMLDetailsElement=>e instanceof HTMLDetailsElement);
        if(matches.length!==1)throw new Error('details control missing or ambiguous');
        const rows=matches[0].open?[]:await run([{kind:'click',target:action.target}]);
        evidence.actions.push({action:original,rows});
        if(!matches[0].open)throw new Error('details did not open');
        continue;
      }
      if(action.kind==='rememberOption'){
        const matches=locate(action.target);
        const select=matches.length===1&&matches[0] instanceof HTMLSelectElement?matches[0]:undefined;
        const options=[...(select?.options??[])].filter(o=>o.textContent?.trim()===action.label);
        if(options.length!==1)throw new Error('missing or ambiguous option '+action.label);
        variables[action.as]=options[0].value;evidence.actions.push({action:original,rows:[]});continue;
      }
      if(action.kind==='rememberLast'){
        const matches=locate(action.target,true);
        const found=matches.at(-1)?.dataset.testid;if(!found)throw new Error('generated control missing');
        // Preserve a full control id for element/field button selection; option values use suffix.
        const prefix=action.target.split('::').at(-1)!;
        variables[action.as]=prefix==='element-'?found.slice(prefix.length):found;
        evidence.actions.push({action:original,rows:[]});continue;
      }
      if(action.kind==='picker'){
        if(!picker){evidence.status='blocked';evidence.reason='native picker adapter not integrated (D-063: System Events only)';return evidence;}
        const before=new Set(locate('elements::element-',true).map(e=>e.dataset.testid));
        const pickerPath=await picker(action.target,action.asset);
        if(action.createdAs){
          const started=performance.now();let added:HTMLElement[]=[];
          do{added=locate('elements::element-',true).filter(e=>!before.has(e.dataset.testid));if(added.length)break;await new Promise(r=>setTimeout(r,20));}while(performance.now()-started<5000);
          if(added.length!==1)throw new Error('new image tree control missing or ambiguous');
          variables[action.createdAs]=added[0].dataset.testid!.slice('element-'.length);
        }
        evidence.actions.push({action:original,rows:[],...(pickerPath?{pickerPath}:{})});continue;
      }
      const gesture=action.kind==='input'?{...action,value:expand(action.value)}:action;
      const rows=await run([gesture]);evidence.actions.push({action:original,rows});
      if(rows.some(r=>r.status==='failed')){evidence.status='failed';evidence.reason=rows.at(-1)?.reason;break;}
    }
  }catch(error){evidence.status='failed';evidence.reason=String(error);}
  return evidence;
}

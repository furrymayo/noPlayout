// Source-derived regression bodies, NOT captures of a running engine. Shapes and
// nullable members follow dec20b5 editor/links.rs and its Rust wire tests.
// Covered adapter cases now replay fields/__fixtures__/link-impact recordings.
// These legacy exports remain for U1-owned interaction tests and uncovered edge cases.
const linked={itemId:'019b0000-0000-7000-8000-000000000201',itemName:'Scorebug',takeId:10,fieldId:'headline',fieldLabel:'Saved headline',variableId:'019b0000-0000-7000-8000-000000000105',variableName:'Period',variableType:'text',format:'identity',resolves:true};
export const wireBodies={
  empty:{showId:null,uses:[],breaks:[]},
  links:{showId:'019b0000-0000-7000-8000-000000000001',uses:[linked,{...linked,fieldId:'accent',fieldLabel:'Accent',variableId:'019b0000-0000-7000-8000-0000000001ff',variableName:null,variableType:null,resolves:false}],breaks:[]},
  renamed:{showId:'019b0000-0000-7000-8000-000000000001',uses:[linked],breaks:[{...linked,control:'id',detail:'newHeadline',fieldKind:null}]},
  notFound:{type:'about:blank',status:404,title:"This graphic couldn't be found.",kind:'notFound'},
  invalid:{type:'about:blank',status:422,title:'This graphic has invalid settings.',kind:'invalid'},
};

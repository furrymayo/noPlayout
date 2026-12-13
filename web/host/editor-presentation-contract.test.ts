import {expect,it} from 'vitest';
import {editorRoutes,type EditorRequest,type EditorResponse,type PreviewCommand} from '../shared/editor-api';
import routes from '../../fixtures/designed/contracts/routes.json';
it('D4 declares contained references separately from runtime assets, with binary PNG download',()=>{
  expect(editorRoutes.referenceUpload).toEqual({method:'POST',path:'/api/v1/editor/references',transport:'http',ifMatch:false,contentType:'multipart/form-data',request:'MultipartFile',response:'UploadedAsset'});
  expect(editorRoutes.referenceDownload).toEqual({method:'GET',path:'/api/v1/editor/references/{hash}',transport:'http',ifMatch:false,contentType:'none',request:'none',response:'PNG'});
  const binary:EditorResponse<'referenceDownload'>=new Blob(['test-only'],{type:'image/png'});
  const upload:EditorRequest<'referenceUpload'>={file:binary};expect(upload.file).toBe(binary);
});
it('D4 presentation is a draft-identified Designed-only operation, without changing clean capture',()=>{
  const identity={leaseId:'lease',documentRevision:2,editSequence:4,requestId:'presentation',draftHash:'d'.repeat(64)};
  const command={...identity,kind:'setPresentation',hiddenElementIds:['title']} satisfies EditorRequest<'previewPresentation'>;
  const typed:PreviewCommand=command;expect(JSON.parse(JSON.stringify(typed))).toEqual(command);
  expect(editorRoutes.previewPresentation).toEqual({method:'POST',path:'/api/v1/editor/preview/leases/{leaseId}/presentation',transport:'http',ifMatch:false,contentType:'application/json',request:'PreviewCommand:setPresentation',response:'PreviewStatus'});
  const capture={...identity,kind:'capture',format:'png',segmentId:'in',timeMs:0,clean:true} satisfies EditorRequest<'previewCapture'>;
  expect(capture.clean).toBe(true);expect(capture).not.toHaveProperty('hiddenElementIds');
  // @ts-expect-error Presentation cannot target an unidentified draft.
  const missing:EditorRequest<'previewPresentation'>={kind:'setPresentation',leaseId:'lease',documentRevision:2,editSequence:4,requestId:'missing',hiddenElementIds:[]};
  expect(missing.kind).toBe('setPresentation');
});
it('D4 keeps all route declarations and the shared snapshot in exact parity',()=>{
  expect(Object.entries(editorRoutes).map(([name,route])=>({name,...route}))).toEqual(routes);
  for(const name of ['referenceUpload','referenceDownload','previewPresentation'])expect(routes.some(row=>row.name===name)).toBe(true);
});

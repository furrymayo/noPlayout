import {call} from '../../lib/api';
import {fillPath} from '../../lib/routes';
import {LINK_IMPACT_ROUTE,type LinkImpactTransport} from '../fields/link-service';
/** Bridge U2's Response transport to the configured client, without a second
 * origin/credential/error policy or consuming its bounded response stream. */
export const linkImpactTransport:LinkImpactTransport=async(path,init)=>{
  const [prefix,suffix]=LINK_IMPACT_ROUTE.path.split('{id}');
  if(init.method!==LINK_IMPACT_ROUTE.method||!path.startsWith(prefix)||!path.endsWith(suffix)||typeof init.body!=='string')throw new Error('Invalid link inspection request');
  const id=decodeURIComponent(path.slice(prefix.length,-suffix.length));
  if(fillPath(LINK_IMPACT_ROUTE.path,{id})!==path)throw new Error('Invalid link inspection path');
  const result=await call<Response>('editor-local:linkImpact',{params:{id},body:JSON.parse(init.body),signal:init.signal??undefined,retryHeld:false,rawResponse:true});
  return result.body;
};

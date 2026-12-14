// Reuse R's single source/output-digest rule. Never equate fresh stub bytes with playable.
import { fileURLToPath } from 'node:url';
import { verifyRuntimeBuild } from '../../web/designed/build-manifest.ts';
const root=fileURLToPath(new URL('../../',import.meta.url));
try {
  const {manifest}=verifyRuntimeBuild(root,fileURLToPath(new URL('../../web/dist/designed/',import.meta.url)),true);
  console.log(JSON.stringify({sourceDigest:manifest.sourceDigest,artifact:manifest.artifact,playable:true}));
} catch(error) {console.error('M5 kit runtime gate FAIL: '+String(error));process.exitCode=1;}

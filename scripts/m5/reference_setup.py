"""Cold-reference registration attestation, not an identity or pixel verdict (r21)."""
import hashlib,json,re
from capture_storage import atomic_json

class SetupStop(RuntimeError):
    verdict='HARNESS_SETUP_STOP'
    def __init__(self,reason):
        self.details=dict(verdict=self.verdict,reason=reason,pixelJudgeInvoked=False,qualification=False)
        super().__init__(self.verdict+': '+reason)

def prepare_reference(client,reference_ctl,archive_path,certified,program_import,out):
    """Preserve real CLI response; bind its package hash and live manifest to certified ZIP."""
    try:
        before=hashlib.sha256(archive_path.read_bytes()).hexdigest()
        if before!=certified['exportSha256']:raise SetupStop('reference archive differs from certified ZIP')
        response=reference_ctl('import',archive_path)
        atomic_json(out/'import-receipt.json',response)
        if not isinstance(response,dict) or not isinstance(program_import,dict):raise SetupStop('missing reference or dumping-source import response')
        digest=response.get('contentHash')
        if not isinstance(digest,str) or not re.fullmatch('[0-9a-f]{64}',digest) or digest!=program_import.get('contentHash'):raise SetupStop('reference import differs from actual certified dumping-source package')
        url=response.get('manifestUrl')
        # Read only the exact path already returned by the certified program import.
        if not isinstance(url,str) or url!=program_import.get('manifestUrl') or not url.startswith('/library/'+digest+'/') or any(c in url for c in ('..','?', '#','\\',':')):raise SetupStop('reference manifest URL differs from certified import')
        manifest=reference_ctl.manifest(url)
        if not isinstance(manifest,dict):raise SetupStop('reference manifest JSON object required')
        marker=manifest.get('v_noplayout_designed',{})
        if manifest!=certified['manifest'] or marker.get('documentId')!=certified['documentId'] or type(marker.get('documentRevision')) is not int or marker['documentRevision']!=certified['revision']:raise SetupStop('reference imported document identity or revision differs from certified export')
        after=hashlib.sha256(archive_path.read_bytes()).hexdigest()
        if after!=before:raise SetupStop('reference ZIP changed during import')
        receipt=dict(verdict='PASS',scope='setup only, not pixels',qualification=False,archiveSha256=after,archiveSha256Before=before,archiveSha256After=after,programContentHash=program_import['contentHash'],programManifestUrl=program_import['manifestUrl'],referenceContentHash=digest,referenceManifestUrl=url,documentId=marker['documentId'],revision=marker['documentRevision'],documentHash=marker.get('documentHash'),contentHash=digest,manifestUrl=url,importResponseSha256=hashlib.sha256((out/'import-receipt.json').read_bytes()).hexdigest(),actualManifest=manifest)
        atomic_json(out/'setup-binding-receipt.json',receipt)
        return receipt
    except SetupStop as error:
        atomic_json(out/'setup-stop.json',error.details);raise
    except (OSError,ValueError,KeyError,TypeError,AttributeError) as error:
        stopped=SetupStop('reference setup/read-back refused: '+type(error).__name__)
        atomic_json(out/'setup-stop.json',stopped.details);raise stopped from error

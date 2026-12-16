"""UNIT-only guard/parser controls, not qualification or installable kit evidence."""
import copy
from contextlib import redirect_stdout
import hashlib
import io
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from typing import Any
from unittest.mock import patch

import evidence
import kit

HEAD='a'*40
ROWS={'previewCapture':'E','apiExports':'K','identityRegistry':'K','thirdPartyF7':'K',
      'receiverPreparation':'K','coLoadReceiver':'K'}
TARGETS=('m5_capture_pair','m5_ndi_transport','m5_coload_transport')
RECEIPTS={'receiverPreparation':'receiver-preparation.json','coLoadReceiver':'coload-receiver.json'}

def put(root,name,data):
    path=root/name;path.parent.mkdir(parents=True,exist_ok=True)
    path.write_bytes(data if isinstance(data,bytes) else (json.dumps(data)+'\n').encode())
    return hashlib.sha256(path.read_bytes()).hexdigest()

def passing_rows():
    return {name:dict(status='PASS',owner=owner,reason='UNIT predicate input only') for name,owner in ROWS.items()}

def unit_stage(root,rows=None,ready=True,head=HEAD):
    for name in kit.REQUIRED:
        if name!='inventory.json':put(root,name,b'UNIT inventory placeholder, never execute/install\n')
    put(root,'VERSION',(head+'\n').encode())
    put(root,'fixtures/designed/acceptance/scenarios.json',dict(ready=ready))
    if rows is not None:put(root,'work/prepared/software.json',dict(head=head,rows=rows))
    kit.write_inventory(root)

def producer_fixture(root) -> tuple[Path,dict[str,Any]]:
    """Deliberately synthetic parser inputs, not fabricated qualification output."""
    base=root/'target/m5-evidence'/HEAD
    package='target/kit/m5-'+HEAD+'-bootstrap-01';inventory={};built={}
    for target in TARGETS:
        raw=('UNIT non-executable bytes '+target+'\n').encode()
        built['target/m5-tests/'+target]=put(root,'target/m5-tests/'+target,raw)
        inventory['bin/tests/'+target]=put(root,package+'/bin/tests/'+target,raw)
    for name in kit.COLOAD_FIXTURE_FILES:
        raw=('UNIT fixture bytes '+name+'\n').encode();put(root,name,raw)
        inventory[name]=put(root,package+'/'+name,raw)
    inventory['VERSION']=put(root,package+'/VERSION',(HEAD+'\n').encode())
    inventory_sha=put(root,package+'/inventory.json',inventory)
    controls=[]
    for target in TARGETS:
        log=target+'.log'
        digest=put(base,log,b'UNIT parser fixture only\nrunning 1 test\ntest unit_control ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n')
        controls.append(dict(name=target,head=HEAD,exitCode=0,log=log,logSha256=digest,
                             executable=package+'/bin/tests/'+target,executableSha256=inventory['bin/tests/'+target]))
    results=[dict(fixture=name,verdict='PASS',processExitCode=0,lossless=dict(identityMatches=True,timeMatches=True,
             absolute=dict(passed=True,failedComponents=0,comparedComponents=100))) for name in evidence.FIXTURES]
    summary=dict(head=HEAD,verdict='PASS',qualification=False,results=results)
    summary_sha=put(base,'UNIT-lossless.json',summary)
    log_sha=put(base,'UNIT-lossless.log',b'UNIT parser control, not an executed natural series\n')
    receipt=dict(format='m5-producer-software/1',head=HEAD,built=built,
        package=dict(root=package,inventorySha256=inventory_sha,files={n:h for n,h in inventory.items() if n!='VERSION'}),
        controls=controls,lossless=dict(head=HEAD,exitCode=0,log='UNIT-lossless.log',logSha256=log_sha,
                                      summary='UNIT-lossless.json',summarySha256=summary_sha))
    for name in RECEIPTS.values():put(base,name,receipt)
    return base,receipt

def unit_source(root,ready=True):
    """Real clean disposable Git source; UNIT files only, no historical Git dependency."""
    for name in kit.BUILD_PRODUCTS+kit.COLOAD_FIXTURE_FILES+[
        'web/dist/host/renderer.html','web/dist/host/ograf-host.js','web/dist/designed/runtime.mjs',
        'web/dist/designed/runtime.sources.json','fixtures/designed/acceptance/scenarios.json',
        'scripts/lib/show-kit.py','web/shared/designed.ts','schemas/m5-identity-registry-v1.schema.json',
        'fixtures/designed/fonts/Barlow-SemiBold.ttf','fixtures/designed/fonts/OFL-Barlow.txt',
        'tests/third-party/ograf-server/UNIT','fixtures/basketball-ograf-package/UNIT']:
        put(root,name,b'UNIT inventory placeholder, never execute/install\n')
    # Candidate inspection still requires the full inventory, not fewer checks.
    for name in kit.REQUIRED:
        if name.startswith(('fixtures/','tests/')) and name!='fixtures/designed/acceptance/scenarios.json':put(root,name,b'UNIT inventory placeholder\n')
    shutil.copytree(kit.ROOT/'scripts/m5',root/'scripts/m5',ignore=shutil.ignore_patterns('__pycache__','*.pyc'))
    shutil.copytree(kit.ROOT/'scripts/kit',root/'scripts/kit')
    put(root,'fixtures/designed/acceptance/scenarios.json',dict(ready=ready))
    (root/'.gitignore').write_text('target/\n__pycache__/\n*.pyc\n')
    def git(*args):return subprocess.check_output(['git','-C',str(root),*args],stderr=subprocess.PIPE,text=True).strip()
    git('init','--initial-branch=unit/readiness')
    git('add','.')
    git('-c','user.name=UNIT','-c','user.email=unit@example.invalid','-c','commit.gpgsign=false','commit','-m','UNIT disposable source only')
    return git('rev-parse','HEAD')

class EvidenceInspectTests(unittest.TestCase):
    """Real disposable Git and CLI/main negatives; no qualification or reader stubs."""
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory();self.addCleanup(self.tmp.cleanup)
        self.root=Path(self.tmp.name).resolve()/'UNIT-source';self.root.mkdir();self.head=unit_source(self.root)
    def stale_native(self):
        self.assertNotEqual(self.head,'0'*40)
        put(self.root,'target/m5-evidence/'+self.head+'/native.json',dict(head='0'*40,UNIT='stale receipt negative only'))
    def assert_rows(self,document,stale):
        self.assertEqual(document['head'],self.head)
        if stale:
            self.assertEqual(set(document['rows']),{'previewCapture'})
            self.assertEqual(document['rows']['previewCapture']['status'],'FAIL')
        else:self.assertEqual(document['rows'],{})
    def test_main_inspect_missing_receipts_names_every_required_row(self):
        with io.StringIO() as output,redirect_stdout(output),patch.object(evidence,'ROOT',self.root),patch.object(sys,'argv',['evidence.py','inspect']):
            with self.assertRaises(ValueError) as refused:evidence.main()
            self.assert_rows(json.loads(output.getvalue()),stale=False)
        for name in ROWS:self.assertIn(name,str(refused.exception))
    def test_main_inspect_stale_receipt_reports_fail_and_names_missing_rows(self):
        self.stale_native()
        with io.StringIO() as output,redirect_stdout(output),patch.object(evidence,'ROOT',self.root),patch.object(sys,'argv',['evidence.py','inspect']):
            with self.assertRaises(ValueError) as refused:evidence.main()
            self.assert_rows(json.loads(output.getvalue()),stale=True)
        for name in ROWS:self.assertIn(name,str(refused.exception))
    def test_cli_inspect_missing_and_stale_receipts_refuse_with_named_rows(self):
        for stale in (False,True):
            with self.subTest(stale=stale):
                if stale:self.stale_native()
                result=subprocess.run([sys.executable,'-W','error::ResourceWarning',str(self.root/'scripts/m5/evidence.py'),'inspect'],
                                      cwd=self.root,capture_output=True,text=True,timeout=30)
                self.assert_rows(json.loads(result.stdout),stale)
                self.assertEqual(result.returncode,1,result.stderr)
                self.assertIn('software integration incomplete',result.stderr)
                for name in ROWS:self.assertIn(name,result.stderr)

class CompleteTests(unittest.TestCase):
    def test_mapping_and_complete_predicate(self):
        self.assertEqual(evidence.REQUIRED_SOFTWARE_ROWS,ROWS)
        evidence.require_complete(passing_rows(),HEAD)
    def test_each_missing_and_fail_is_named(self):
        for name in ROWS:
            for status in (None,'FAIL','PENDING','STOP'):
                with self.subTest(name=name,status=status):
                    rows=passing_rows()
                    if status is None:del rows[name]
                    else:rows[name]['status']=status
                    with self.assertRaisesRegex(ValueError,name):evidence.require_complete(rows,HEAD)
    def test_all_problems_and_extra_fail_named(self):
        rows={'extra':dict(status='FAIL')}
        with self.assertRaises(ValueError) as caught:evidence.require_complete(rows,HEAD)
        for name in (*ROWS,'extra'):self.assertIn(name,str(caught.exception))
    def test_invalid_heads_and_optional_row_head(self):
        for head in ('',HEAD.upper(),'a'*39,'g'*40,HEAD+'\n',None):
            with self.subTest(head=head),self.assertRaises(ValueError):evidence.require_complete(passing_rows(),head)
        rows=passing_rows();rows['apiExports']['head']='b'*40
        with self.assertRaisesRegex(ValueError,'apiExports'):evidence.require_complete(rows,HEAD)

class InspectionTests(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory();self.addCleanup(self.tmp.cleanup);self.root=Path(self.tmp.name).resolve()/'UNIT-stage'
    def test_each_missing_and_failed_row_refused_with_real_inventory(self):
        for name in ROWS:
            for status in (None,'FAIL'):
                with self.subTest(name=name,status=status):
                    rows=passing_rows()
                    if status is None:del rows[name]
                    else:rows[name]['status']=status
                    unit_stage(self.root,rows)
                    result=kit.inspect(self.root)
                    self.assertEqual(result['verdict'],'FAIL');self.assertIn(name,' '.join(result['errors']))
    def test_candidate_accepts_large_valid_scenario_metadata_without_software_gate(self):
        unit_stage(self.root,ready=False)
        put(self.root,'fixtures/designed/acceptance/scenarios.json',dict(ready=False,UNIT_padding='x'*(4*1024*1024)))
        kit.write_inventory(self.root)
        result=kit.inspect(self.root,require_ready=False)
        self.assertEqual(result,dict(verdict='PASS',missing=[],errors=[],evidence='inventory-only, not M2/NDI/authoring acceptance'))
    def test_candidate_accepts_large_valid_inventory_metadata(self):
        unit_stage(self.root,ready=False)
        path=self.root/'inventory.json';path.write_bytes(b' '*(4*1024*1024)+path.read_bytes())
        self.assertEqual(kit.inspect(self.root,require_ready=False)['verdict'],'PASS')
    def test_candidate_keeps_original_inventory_json_exception(self):
        unit_stage(self.root,ready=False);put(self.root,'inventory.json',b'UNIT invalid JSON')
        with self.assertRaises(json.JSONDecodeError):kit.inspect(self.root,require_ready=False)
    def test_candidate_keeps_original_identity_and_hash_errors(self):
        unit_stage(self.root,ready=False)
        put(self.root,'VERSION',b'UNIT invalid head\n');kit.write_inventory(self.root)
        self.assertEqual(kit.inspect(self.root,require_ready=False)['errors'],['invalid head stamp'])
        unit_stage(self.root,ready=False);put(self.root,'bin/noplayout-app',b'UNIT altered bytes')
        self.assertEqual(kit.inspect(self.root,require_ready=False)['errors'],['kit hash mismatch: bin/noplayout-app'])
    def test_ready_false_refused_even_with_pass_rows(self):
        unit_stage(self.root,passing_rows(),ready=False)
        self.assertEqual(kit.inspect(self.root)['verdict'],'FAIL')
        self.assertEqual(kit.inspect(self.root,require_ready=False)['verdict'],'PASS')
    def test_missing_and_deleted_summary_refused_even_after_reinventory(self):
        unit_stage(self.root,passing_rows());(self.root/'work/prepared/software.json').unlink()
        self.assertEqual(kit.inspect(self.root)['verdict'],'FAIL')
        # Original inventory-only inspection raises when an inventoried extra file is gone.
        with self.assertRaises(FileNotFoundError):kit.inspect(self.root,require_ready=False)
        kit.write_inventory(self.root)
        self.assertEqual(kit.inspect(self.root)['verdict'],'FAIL')
        self.assertEqual(kit.inspect(self.root,require_ready=False)['verdict'],'PASS')
    def test_extra_failed_row_refused(self):
        rows=passing_rows();rows['UNIT-extra']=dict(status='FAIL')
        unit_stage(self.root,rows);result=kit.inspect(self.root)
        self.assertEqual(result['verdict'],'FAIL');self.assertIn('UNIT-extra',' '.join(result['errors']))
    def test_tampered_summary_refused_by_inventory(self):
        unit_stage(self.root,passing_rows());put(self.root,'work/prepared/software.json',dict(head='b'*40,rows=passing_rows()))
        result=kit.inspect(self.root);self.assertEqual(result['verdict'],'FAIL');self.assertIn('hash mismatch',' '.join(result['errors']))
        kit.write_inventory(self.root)
        result=kit.inspect(self.root);self.assertEqual(result['verdict'],'FAIL');self.assertIn('head',' '.join(result['errors']))
    def test_summary_must_be_inventory_covered(self):
        unit_stage(self.root)
        put(self.root,'work/prepared/software.json',dict(head=HEAD,rows=passing_rows()))
        self.assertEqual(kit.inspect(self.root)['verdict'],'FAIL')
    def test_summary_malformed_refused(self):
        for raw in (b'null',b'[]',b'{}',b'not JSON'):
            unit_stage(self.root,passing_rows());put(self.root,'work/prepared/software.json',raw);kit.write_inventory(self.root)
            self.assertEqual(kit.inspect(self.root)['verdict'],'FAIL')

class ProducerReceiptTests(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory();self.addCleanup(self.tmp.cleanup);self.root=Path(self.tmp.name).resolve()
        self.base,self.receipt=producer_fixture(self.root)
    def write(self,receipt):
        for name in RECEIPTS.values():put(self.base,name,receipt)
    def assert_refused(self):
        rows=evidence.software_rows(self.root,HEAD)
        for name in RECEIPTS:self.assertEqual(rows[name]['status'],'FAIL',rows[name])
    def test_unit_parser_shape_passes_but_is_not_qualification(self):
        rows=evidence.software_rows(self.root,HEAD)
        for name in RECEIPTS:self.assertEqual(rows[name]['status'],'PASS',rows[name])
    def test_missing_is_absent_not_pass(self):
        for name in RECEIPTS.values():(self.base/name).unlink()
        rows=evidence.software_rows(self.root,HEAD)
        for name in RECEIPTS:self.assertNotIn(name,rows)
    def test_stale_empty_malformed_and_wrong_format(self):
        for field,value in (('head','b'*40),('head',''),('format','other'),('controls',[]),('built',{})):
            with self.subTest(field=field,value=value):
                receipt=copy.deepcopy(self.receipt);receipt[field]=value;self.write(receipt);self.assert_refused()
        for raw in (b'',b'{}',b'null',b'[]',b'invalid'):
            for name in RECEIPTS.values():put(self.base,name,raw)
            self.assert_refused()
    def test_all_built_and_packaged_and_fixture_hashes_bind_actual_files(self):
        paths=list(self.receipt['built'])+[self.receipt['package']['root']+'/'+n for n in self.receipt['package']['files']]+kit.COLOAD_FIXTURE_FILES
        for path in paths:
            with self.subTest(path=path):
                original=(self.root/path).read_bytes();put(self.root,path,b'UNIT tampered');self.assert_refused();put(self.root,path,original)
    def test_version_and_inventory_binding(self):
        package=self.receipt['package']['root']
        for name in ('VERSION','inventory.json'):
            path=self.root/package/name;original=path.read_bytes();put(path.parent,name,b'UNIT tampered');self.assert_refused();put(path.parent,name,original)
    def test_required_controls_are_lane_specific(self):
        for target in TARGETS:
            receipt=copy.deepcopy(self.receipt);receipt['controls']=[c for c in receipt['controls'] if c['name']!=target];self.write(receipt)
            rows=evidence.software_rows(self.root,HEAD)
            self.assertEqual(rows['coLoadReceiver']['status'],'FAIL' if target=='m5_coload_transport' else 'PASS')
            self.assertEqual(rows['receiverPreparation']['status'],'PASS' if target=='m5_coload_transport' else 'FAIL')
    def test_control_head_exit_executable_and_digest_refused(self):
        for field,value in (('head','b'*40),('exitCode',1),('exitCode',False),('executable','target/m5-tests/m5_capture_pair'),('executableSha256','0'*64),('logSha256','0'*64)):
            receipt=copy.deepcopy(self.receipt);receipt['controls'][0][field]=value;self.write(receipt);self.assert_refused()
    def test_not_a_label_zero_selection_or_failed_suite(self):
        for text in (b'PASS\n',b'',b'running 0 tests\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 0s\n',
                     b'running 1 test\ntest unit_control ... FAILED\ntest result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0s\n',
                     b'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0s\n'):
            receipt=copy.deepcopy(self.receipt);receipt['controls'][0]['logSha256']=put(self.base,receipt['controls'][0]['log'],text)
            self.write(receipt);self.assert_refused()
    def test_lossless_rejects_declarative_empty_stale_failed_or_incomplete_results(self):
        original=json.loads((self.base/'UNIT-lossless.json').read_bytes())
        changes=[('head','b'*40),('verdict','FAIL'),('qualification',True),('results',[]),('results',[dict(verdict='PASS')]),('results',original['results'][:-1])]
        for field,value in changes:
            summary=copy.deepcopy(original);summary[field]=value;receipt=copy.deepcopy(self.receipt)
            receipt['lossless']['summarySha256']=put(self.base,'UNIT-lossless.json',summary);self.write(receipt);self.assert_refused()
        for path,value in ((('processExitCode',),1),(('lossless','identityMatches'),False),(('lossless','timeMatches'),False),
                           (('lossless','absolute','failedComponents'),1),(('lossless','absolute','comparedComponents'),0)):
            summary=copy.deepcopy(original);cursor=summary['results'][0]
            for key in path[:-1]:cursor=cursor[key]
            cursor[path[-1]]=value;receipt=copy.deepcopy(self.receipt)
            receipt['lossless']['summarySha256']=put(self.base,'UNIT-lossless.json',summary);self.write(receipt);self.assert_refused()
    def test_lossless_log_summary_hash_and_head_exit_bindings(self):
        for field,value in (('head','b'*40),('exitCode',1),('summarySha256','0'*64),('logSha256','0'*64)):
            receipt=copy.deepcopy(self.receipt);receipt['lossless'][field]=value;self.write(receipt);self.assert_refused()
        receipt=copy.deepcopy(self.receipt);receipt['lossless']['logSha256']=put(self.base,'UNIT-lossless.log',b'');self.write(receipt);self.assert_refused()
    def test_unsafe_and_oversized_evidence_refused(self):
        for value in ('../escape','/absolute','nested/../../escape','bad\\file','bad:file'):
            receipt=copy.deepcopy(self.receipt);receipt['controls'][0]['log']=value;self.write(receipt);self.assert_refused()
        receipt=copy.deepcopy(self.receipt)
        receipt['controls'][0]['logSha256']=put(self.base,receipt['controls'][0]['log'],b'x'*(4*1024*1024+1));self.write(receipt);self.assert_refused()
    @unittest.skipUnless(__import__('os').name=='posix','POSIX symlink containment control')
    def test_symlink_receipt_log_binary_and_parent_refused(self):
        for path in (self.base/'receiver-preparation.json',self.base/'m5_capture_pair.log',self.root/'target/m5-tests/m5_capture_pair'):
            original=path.read_bytes();outside=self.root/'UNIT-outside';outside.write_bytes(original);path.unlink();path.symlink_to(outside)
            rows=evidence.software_rows(self.root,HEAD);self.assertEqual(rows['receiverPreparation']['status'],'FAIL')
            path.unlink();path.write_bytes(original)
        folder=self.root/'target/m5-tests';moved=self.root/'UNIT-binaries';folder.rename(moved);folder.symlink_to(moved,target_is_directory=True);self.assert_refused()
    def test_missing_referenced_files_and_duplicate_controls_refuse(self):
        for name in ('m5_capture_pair.log','UNIT-lossless.log','UNIT-lossless.json'):
            path=self.base/name;raw=path.read_bytes();path.unlink();self.assert_refused();path.write_bytes(raw)
        receipt=copy.deepcopy(self.receipt);receipt['controls'].append(copy.deepcopy(receipt['controls'][0]));self.write(receipt);self.assert_refused()
    def test_json_and_summary_size_limits_stay_bounded(self):
        oversized=b' '*(4*1024*1024)+b'{}'
        receipt=copy.deepcopy(self.receipt);receipt['lossless']['summarySha256']=put(self.base,'UNIT-lossless.json',oversized)
        self.write(receipt);self.assert_refused()
        for name in RECEIPTS.values():put(self.base,name,oversized)
        self.assert_refused()
    def test_inventory_required_artifacts_cannot_disagree_with_receipt(self):
        package=self.receipt['package']['root'];inventory=json.loads((self.root/package/'inventory.json').read_bytes())
        inventory['bin/tests/m5_capture_pair']='0'*64
        receipt=copy.deepcopy(self.receipt);receipt['package']['inventorySha256']=put(self.root,package+'/inventory.json',inventory)
        self.write(receipt);self.assert_refused()
    def test_large_binaries_stream_hash_instead_of_evidence_read_limit(self):
        package=self.receipt['package']['root'];inventory=json.loads((self.root/package/'inventory.json').read_bytes())
        raw=b'UNIT binary bytes\n'*(300000)
        for target in TARGETS:
            digest=put(self.root,'target/m5-tests/'+target,raw);put(self.root,package+'/bin/tests/'+target,raw)
            self.receipt['built']['target/m5-tests/'+target]=digest
            inventory['bin/tests/'+target]=digest;self.receipt['package']['files']['bin/tests/'+target]=digest
            next(c for c in self.receipt['controls'] if c['name']==target)['executableSha256']=digest
        self.receipt['package']['inventorySha256']=put(self.root,package+'/inventory.json',inventory);self.write(self.receipt)
        for name in RECEIPTS:self.assertEqual(evidence.software_rows(self.root,HEAD)[name]['status'],'PASS')

class PackageBoundaryTests(unittest.TestCase):
    def test_real_package_refuses_missing_receipts_before_creating_stage_or_archive(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp).resolve()/'UNIT-source';root.mkdir();head=unit_source(root)
            self.assertEqual(evidence.software_rows(root,head),{})
            stage=root/'target/kit/UNIT-ordinary'
            with patch.object(kit,'ROOT',root):
                with self.assertRaisesRegex(ValueError,'previewCapture'):kit.package(stage)
            self.assertFalse(stage.exists());self.assertFalse(stage.with_suffix('.tar.gz').exists())
    def test_candidate_missing_rows_stays_pending_and_has_no_archive(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp).resolve()/'UNIT-source';root.mkdir();unit_source(root,ready=False);stage=root/'target/kit/UNIT-candidate'
            with patch.object(kit,'ROOT',root):result=kit.package(stage,candidate=True)
            self.assertEqual(result['verdict'],'PENDING');self.assertFalse(stage.with_suffix('.tar.gz').exists())
            self.assertEqual(kit.inspect(stage,require_ready=False)['verdict'],'PASS')
            self.assertEqual(kit.inspect(stage,require_ready=True)['verdict'],'FAIL')
    def test_dry_run_ready_source_rejects_failed_other_head_or_missing_staged_summary(self):
        # UNIT source-row fixture only: no fresh software/qualification claim.
        # Stage, inventory, ordinary inspector and completeness predicate are real.
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp).resolve()/'UNIT-source';root.mkdir();head=unit_source(root)
            for fault in ('failed-row','other-head','missing'):
                with self.subTest(fault=fault):
                    stage=root/'target/kit'/('UNIT-'+fault);rows=passing_rows()
                    if fault=='failed-row':rows['receiverPreparation']['status']='FAIL'
                    unit_stage(stage,None if fault=='missing' else rows,head=head)
                    if fault=='other-head':
                        put(stage,'work/prepared/software.json',dict(head='b'*40,rows=rows));kit.write_inventory(stage)
                    self.assertEqual(kit.inspect(stage,require_ready=True)['verdict'],'FAIL')
                    self.assertEqual(kit.inspect(stage,require_ready=False)['verdict'],'PASS')
                    with patch.object(evidence,'software_rows',return_value=passing_rows()) as source_rows:
                        report:Any=kit.dry_run(root,stage,lambda _:dict(verdict='PASS'))
                    source_rows.assert_called_once_with(root,head)
                    self.assertEqual(report['sourceReadiness']['integrationBlocks'],[])
                    self.assertEqual(report['readiness']['softwareIntegration']['status'],'PASS')
                    self.assertEqual(report['verdict'],'FAIL')
                    self.assertEqual(report['readiness']['candidateInventory']['status'],'FAIL')
                    self.assertEqual(report['readiness']['reviewAndStaging']['status'],'STOP')
                    for name in ('nativeTransfer','ndiF1F7','recoveryOnM2','coLoadOnM2','nativeAuthoringAndBehaviours'):
                        self.assertEqual(report['readiness'][name]['status'],'PENDING');self.assertEqual(report['readiness'][name]['owner'],'Caleb')
    def test_dry_run_not_ready_bootstrap_retains_inventory_only_inspection(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp).resolve()/'UNIT-source';root.mkdir();unit_source(root,ready=False)
            stage=root/'target/kit/UNIT-candidate';unit_stage(stage,ready=False)
            with patch.object(evidence,'software_rows',return_value=passing_rows()):
                report:Any=kit.dry_run(root,stage,lambda _:dict(verdict='PASS'))
            self.assertTrue(report['sourceReadiness']['integrationBlocks'])
            self.assertEqual(report['readiness']['candidateInventory']['status'],'PASS')
            self.assertEqual(report['verdict'],'STOP')
    def test_dry_run_missing_software_failure_not_hidden_by_review_stop(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp).resolve()/'UNIT-source';root.mkdir();unit_source(root)
            report:Any=kit.dry_run(root,root/'target/kit/absent',lambda _:dict(verdict='PASS'))
            self.assertEqual(report['readiness']['softwareIntegration']['status'],'FAIL')
            self.assertEqual(report['verdict'],'FAIL')
            for name in ROWS:self.assertEqual(report['readiness'][name]['status'],'PENDING')
            self.assertEqual(report['readiness']['reviewAndStaging']['status'],'STOP')
            self.assertEqual(report['readiness']['reviewAndStaging']['owner'],'franky')
            reason=report['readiness']['reviewAndStaging']['reason']
            for text in ('parent review/staging authorization pending','physical Caleb rows remain unqualified','no install/merge/release claimed'):
                self.assertIn(text,reason)
            self.assertNotIn('staging/archive explicitly out of scope',reason)
            for name in ('nativeTransfer','ndiF1F7','recoveryOnM2','coLoadOnM2','nativeAuthoringAndBehaviours'):
                self.assertEqual(report['readiness'][name]['status'],'PENDING');self.assertEqual(report['readiness'][name]['owner'],'Caleb')

if __name__=='__main__':unittest.main()

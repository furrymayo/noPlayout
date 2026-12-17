"""Only the dedicated, build-time-instrumented engine is eligible for recovery runs."""
import hashlib
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
spec=importlib.util.spec_from_file_location('recovery_env_run',Path(__file__).with_name('run.py'))
assert spec and spec.loader
run=importlib.util.module_from_spec(spec);spec.loader.exec_module(run)
class RecoveryEnvironmentTests(unittest.TestCase):
    def prepared(self,root):
        # Logic vectors, not real authoring receipts or startup evidence.
        engine=root/'bin/recovery/noplayout-engine';engine.parent.mkdir(parents=True);engine.write_bytes(b'synthetic inventory placeholder')
        head='a'*40;(root/'VERSION').write_text(head+'\n')
        schema=root/'schemas/m5-identity-registry-v1.schema.json';schema.parent.mkdir()
        schema.write_bytes((Path(__file__).resolve().parents[2]/'schemas/m5-identity-registry-v1.schema.json').read_bytes())
        registry=root/'work/prepared/identity-registry.json';registry.parent.mkdir(parents=True)
        registry.write_text(json.dumps(dict(format='m5-identity-registry/1',documents=[dict(documentId='unit-only-'+str(i),fixture=i,segments={'in':1}) for i in range(1,9)])))
        proof=registry.with_name('identity-registry-receipt.json')
        proof.write_text(json.dumps(dict(format='m5-identity-registry-receipt/1',head=head,registrySha256=hashlib.sha256(registry.read_bytes()).hexdigest(),schemaSha256=hashlib.sha256(schema.read_bytes()).hexdigest())))
        self.inventory(root)
        return engine,registry,proof
    def inventory(self,root):
        (root/'inventory.json').write_text(json.dumps({p.relative_to(root).as_posix():hashlib.sha256(p.read_bytes()).hexdigest() for p in root.rglob('*') if p.is_file() and p.name!='inventory.json'}))
    def test_missing_instrumented_engine_never_falls_back_to_ordinary_engine(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp);(root/'bin').mkdir();(root/'bin/noplayout-engine').write_bytes(b'synthetic inventory placeholder')
            with self.assertRaises(ValueError):run.recovery_environment(root)
    def test_recovery_bin_is_separate_and_children_still_use_reviewed_ordinary_paths(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp);engine,registry,_=self.prepared(root)
            env=run.recovery_environment(root)
            self.assertEqual(Path(env['NOPLAYOUT_M5_IDENTITY_REGISTRY']),registry)
            self.assertEqual(Path(env['NOPLAYOUT_BIN']),engine.parent)
            self.assertEqual(Path(env['NOPLAYOUT_OUTPUT']),root/'bin/noplayout-output')
            self.assertEqual(Path(env['NOPLAYOUT_RENDERER']),root/'bin/noplayout-renderer.app/Contents/MacOS/noplayout-renderer')
    def test_missing_altered_unreceipted_or_stale_registry_is_refused(self):
        for fault in ('missing','missing-receipt','unlisted','altered','receipt-hash','stale-head','schema-hash','wrong-format'):
            with self.subTest(fault=fault),tempfile.TemporaryDirectory() as tmp:
                root=Path(tmp);_,registry,proof=self.prepared(root)
                if fault=='missing':registry.unlink()
                elif fault=='missing-receipt':proof.unlink()
                elif fault=='unlisted':
                    inv=json.loads((root/'inventory.json').read_text());inv.pop('work/prepared/identity-registry.json');(root/'inventory.json').write_text(json.dumps(inv))
                elif fault=='altered':registry.write_text(registry.read_text()+' ')
                else:
                    body=json.loads(proof.read_text())
                    key,value={'receipt-hash':('registrySha256','0'*64),'stale-head':('head','b'*40),'schema-hash':('schemaSha256','0'*64),'wrong-format':('format','not-a-registry-receipt')}[fault]
                    body[key]=value;proof.write_text(json.dumps(body));self.inventory(root)
                with self.assertRaisesRegex(ValueError,'registry'):run.recovery_environment(root)
    def test_registry_symlink_is_not_an_inventory_verified_file(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp);_,registry,_=self.prepared(root);moved=registry.with_suffix('.outside')
            registry.rename(moved);registry.symlink_to(moved);self.inventory(root)
            with self.assertRaisesRegex(ValueError,'registry'):run.recovery_environment(root)
if __name__=='__main__':unittest.main()

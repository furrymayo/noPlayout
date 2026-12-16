"""Infrastructure controls never launch or restart Docker."""
import importlib,json,sys,tempfile,unittest
from pathlib import Path
from unittest.mock import patch

class DockerInfrastructureTests(unittest.TestCase):
    def test_missing_socket_reports_infra_not_failure_or_zero_drop(self):
        m=importlib.import_module('thirdparty')
        with tempfile.TemporaryDirectory() as tmp:
            r=m.docker_status(Path(tmp)/'absent.sock')
            self.assertEqual(r['verdict'],'INFRA_BLOCKED_DOCKER');self.assertFalse(r['socketPresent']);self.assertFalse(r['socketIsSocket'])
    def test_main_skips_all_docker_commands_if_socket_absent(self):
        m=importlib.import_module('thirdparty')
        with tempfile.TemporaryDirectory() as tmp:
            out=Path(tmp)/'run';proof={'verdict':'INFRA_BLOCKED_DOCKER','socketPresent':False,'socketIsSocket':False,'socketPath':'unit absent'}
            with patch.object(m,'docker_status',return_value=proof,create=True),patch.object(m.subprocess,'check_output',side_effect=AssertionError('no docker call')),patch.object(m.subprocess,'Popen',side_effect=AssertionError('no docker call')),patch.object(sys,'argv',['thirdparty.py',str(Path(tmp)/'fixture'),str(out)]):
                self.assertEqual(m.main(),0)
            r=json.loads((out/'result.json').read_text());self.assertEqual(r['verdict'],'INFRA_BLOCKED_DOCKER');self.assertFalse(r['captureStarted'])

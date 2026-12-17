"""Container command safety only; real F7 execution has its own retained report."""
import unittest
import thirdparty as m
class ContainerTests(unittest.TestCase):
    def test_only_a_unique_m5k_container_gets_loopback_publish_auto_remove_and_internal_timeout(self):
        args=m.command('m5k-unit','sha256:'+'a'*64,'/owned/cid','unit')
        self.assertIn('--rm',args);self.assertIn('127.0.0.1::8080',args)
        self.assertEqual(args[-4:],['timeout','180','node','dist/main.js'])
        with self.assertRaises(ValueError):m.command('robin-a0-ograf','sha256:'+'a'*64,'/owned/cid','unit')
if __name__=='__main__':unittest.main()

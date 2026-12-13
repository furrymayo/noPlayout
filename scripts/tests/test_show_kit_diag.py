#!/usr/bin/env python3
"""show-kit --diag wiring (ADR 0177): env/session flags and the vm_stat sampler. No app launched."""
import importlib.util
import json
from pathlib import Path
import sys
import tempfile
import time
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/lib"))


def load(name, file):
    spec = importlib.util.spec_from_file_location(name, ROOT / "scripts/lib" / file)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module


kit = load("show_kit_diag_test", "show-kit.py")

VM_STAT = """Mach Virtual Memory Statistics: (page size of 16384 bytes)
Pages free:                               77015.
Pages active:                            365048.
Pages inactive:                          316221.
Pages speculative:                        51198.
Pages throttled:                              0.
Pages wired down:                        217177.
Pages purgeable:                           8590.
"Translation faults":               24490863537.
Pages copy-on-write:                 2666758894.
Pages stored in compressor:              513197.
Pages occupied by compressor:             18034.
Decompressions:                        19749839.
Compressions:                          40592729.
Pageins:                              434557078.
Pageouts:                                214110.
Swapins:                                  50482.
Swapouts:                                123636.
"""


class Tests(unittest.TestCase):
    def test_diag_sets_the_renderer_knob_only_when_asked(self):
        with tempfile.TemporaryDirectory(prefix="kit-diag-") as temp:
            raw = Path(temp)
            plain = kit.app_env(raw, raw / "data", raw)
            diag = kit.app_env(raw, raw / "data", raw, diag=True)
        self.assertNotIn("NOPLAYOUT_RENDERER_DIAG", plain)
        self.assertEqual(diag["NOPLAYOUT_RENDERER_DIAG"], "1")
        # The knob is the only difference; the rest of the kit's environment is unchanged.
        self.assertEqual({k: v for k, v in diag.items() if k != "NOPLAYOUT_RENDERER_DIAG"}, plain)
        self.assertEqual(plain["NOPLAYOUT_UI_TRACE"], "1")
        self.assertFalse([k for k in plain if k.startswith("NOPLAYOUT_") and k not in (
            "NOPLAYOUT_DATA_DIR", "NOPLAYOUT_ENGINE", "NOPLAYOUT_BIN", "NOPLAYOUT_HOST_DIR",
            "NOPLAYOUT_SHOW_APP_LOG", "NOPLAYOUT_UI_TRACE")])

    def test_session_records_the_diag_flag(self):
        with tempfile.TemporaryDirectory(prefix="kit-diag-") as temp:
            root = Path(temp)
            (root / "VERSION").write_text("m1-test aarch64-apple-darwin\n")
            off = kit.session_metadata(root, "Aqua", "api", False, True)
            on = kit.session_metadata(root, "Aqua", "api", False, True, diag=True)
        self.assertIs(off["diag"], False)
        self.assertIs(on["diag"], True)
        self.assertEqual(on["mode"], "api")
        self.assertEqual(json.loads(json.dumps(on))["kit"], "m1-test aarch64-apple-darwin")

    def test_launchers_are_in_the_kit_manifest(self):
        for name in ("RUN-SHOW-API-DIAG.command", "RUN-SHOW-API.command", "scripts/k2g-attribute.py"):
            self.assertIn(name, kit.PATHS)
            self.assertTrue((ROOT / "scripts/kit" / name).exists() or (ROOT / name).exists(), name)

    def test_vm_stat_parser_reads_pages_and_counters(self):
        values = kit.parse_vm_stat(VM_STAT)
        self.assertEqual(values, {"page_size": 16384, "free": 77015, "active": 365048, "inactive": 316221,
                                  "wired": 217177, "compressed": 18034, "pageins": 434557078, "pageouts": 214110,
                                  "swapins": 50482, "swapouts": 123636})
        self.assertEqual(kit.parse_vm_stat("")["free"], 0)
        self.assertEqual(kit.parse_vm_stat("garbage: x\n")["page_size"], 0)

    def test_sampler_writes_a_csv_row_per_sample_until_stopped(self):
        with tempfile.TemporaryDirectory(prefix="kit-diag-") as temp:
            path = Path(temp) / "logs" / "vm.csv"
            calls = []
            def run():
                calls.append(1)
                return VM_STAT
            sampler = kit.VmStatSampler(path, run=run, interval=0.01).start()
            end = time.monotonic() + 2
            while len(calls) < 3 and time.monotonic() < end:
                time.sleep(0.01)
            sampler.stop()
            rows = path.read_text().splitlines()
        self.assertEqual(rows[0], "utc_ms,page_size,free,active,inactive,wired,compressed,pageins,pageouts,swapins,swapouts")
        self.assertGreaterEqual(len(rows), 4)
        first = rows[1].split(",")
        self.assertEqual(first[1:], ["16384", "77015", "365048", "316221", "217177", "18034", "434557078", "214110", "50482", "123636"])
        self.assertGreater(int(first[0]), 1_700_000_000_000)

    def test_a_failing_vm_stat_does_not_stop_the_sampler(self):
        with tempfile.TemporaryDirectory(prefix="kit-diag-") as temp:
            path = Path(temp) / "vm.csv"
            count = []
            def run():
                count.append(1)
                if len(count) == 1:
                    raise OSError("no vm_stat")
                return VM_STAT
            sampler = kit.VmStatSampler(path, run=run, interval=0.01).start()
            end = time.monotonic() + 2
            while len(count) < 3 and time.monotonic() < end:
                time.sleep(0.01)
            sampler.stop()
            rows = path.read_text().splitlines()
        self.assertGreaterEqual(len(rows), 2)


if __name__ == "__main__":
    unittest.main()

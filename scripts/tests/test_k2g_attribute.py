#!/usr/bin/env python3
"""scripts/k2g-attribute.py on the SYNTHETIC fixture (ADR 0177): attribution, verdicts, tables, .gz input.

The fixture is hand-written parser evidence (fixtures/k2g-attribute-synthetic.log), not a show measurement.
Run: python3 -m unittest discover -s scripts/tests -v
"""
import gzip
import importlib.util
import io
import json
from contextlib import redirect_stdout
from pathlib import Path
import shutil
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
FIXTURE = Path(__file__).with_name("fixtures") / "k2g-attribute-synthetic.log"
T0 = 1796904000000  # 2026-12-10T12:00:00Z, the fixture's base


def load():
    spec = importlib.util.spec_from_file_location("k2g_attribute_test", ROOT / "scripts/k2g-attribute.py")
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules["k2g_attribute_test"] = module
    spec.loader.exec_module(module)
    return module


k2g = load()


def results_folder(temp, gz=False, vm=True):
    folder = Path(temp) / "host-20261210T120000000000Z-show-api"
    (folder / "logs").mkdir(parents=True)
    if gz:
        with gzip.open(folder / "logs" / "app.log.gz", "wb") as out:
            out.write(FIXTURE.read_bytes())
    else:
        shutil.copyfile(FIXTURE, folder / "logs" / "app.log")
    if vm:
        (folder / "logs" / "vm.csv").write_text(
            "utc_ms,page_size,free,active,inactive,wired,compressed,pageins,pageouts,swapins,swapouts\n"
            "%d,16384,64000,300000,200000,100000,20000,1000,10,5,7\n"
            "%d,16384,32000,310000,210000,100000,50000,1200,40,9,27\n"
            "%d,16384,48000,305000,205000,100000,30000,1300,45,11,30\n" % (T0, T0 + 1000, T0 + 2000))
    return folder


class Tests(unittest.TestCase):
    def test_fixture_is_labelled_synthetic_and_carries_ansi(self):
        raw = FIXTURE.read_text()
        self.assertTrue(raw.startswith("# SYNTHETIC"))
        self.assertIn("\x1b[31mERROR", raw)
        self.assertNotIn("\x1b", k2g.strip_ansi(raw))

    def test_tracing_timestamps_become_epoch_ms(self):
        match = k2g.TRACING.match("2026-12-10T12:00:01.400000Z ERROR noplayout_core::supervisor: K2g: x inc=3")
        self.assertEqual(k2g.tracing_ms(match.groups()[:7]), T0 + 1400)
        self.assertEqual(match[10], "K2g: x inc=3")

    def test_k2g_with_an_overlapping_long_task_is_attributed_by_the_unanswered_probe(self):
        run = k2g.parse(k2g.read_log(results_folder(tempfile.mkdtemp(prefix="k2g-"))))
        reports = k2g.k2g_reports(run)
        self.assertEqual(len(reports), 2, "the `K2g ignored` grace line is not a K2g")
        first = reports[0]
        self.assertEqual((first["at_ms"], first["inc"], first["probe_seq"], first["channel"], first["channel_name"]),
                         (T0 + 1400, "3", "42", "1", "Main"))
        self.assertEqual(first["renderer"], "ch 1 slot a")
        self.assertEqual(first["how"], "probe unanswered 100 ms before the kill")
        self.assertTrue(first["paintstall"].startswith("noplayout-output: PaintStall inc 3 probe 42"))
        self.assertTrue(first["verdict"].startswith("longtask 320.0 ms at @%d (stall window @%d..@%d) during=aaaa1111:import,aaaa1111:graphic-load"
                                                    % (T0 + 1100, T0 + 1040, T0 + 1400)), first["verdict"])
        # The window lists the renderer's lines in time order by their own stamps, page lines by @, not receipt.
        kinds = [line.split(" ", 3)[3][:12] for line in first["lines"]]
        self.assertEqual([line.split(" ")[0] for line in first["lines"]], ["-1250", "-900", "-400", "-400", "-300", "-150", "-100", "+100"])
        self.assertEqual(kinds, ["page on chan", "second paint", "load-start i", "load-end ins", "longtask dur", "ui-thread bu", "probe 42 una", "second paint"])
        self.assertTrue(all(" active " in line for line in first["lines"]))

    def test_k2g_without_a_page_long_task_names_the_renderer_busy_lines(self):
        run = k2g.parse(k2g.read_log(results_folder(tempfile.mkdtemp(prefix="k2g-"))))
        second = k2g.k2g_reports(run)[1]
        self.assertEqual((second["renderer"], second["channel_name"]), ("ch 2 slot a", "Video Board"))
        self.assertEqual(second["how"], "probe unanswered 150 ms before the kill")
        self.assertEqual(second["verdict"], "no page long task in the window (stall window @%d..@%d); renderer: ui-thread busy 120 ms (pump request: 119 ms; pump 118500 us) @%d"
                         % (T0 + 20050, T0 + 20400, T0 + 20300))
        # The late answer stamped at its probe time is inside the window; the loaf at +9 s is not.
        self.assertIn("-300 ms active probe 7 answered +310 ms (probe @%d)" % (T0 + 20100), second["lines"])
        self.assertFalse([line for line in second["lines"] if "loaf" in line])

    def test_fallback_attribution_is_the_renderer_that_went_silent(self):
        lines = [line for line in k2g.read_log(results_folder(tempfile.mkdtemp(prefix="k2g-"))) if "unanswered" not in line]
        reports = k2g.k2g_reports(k2g.parse(lines))
        # Without the unanswered line, ch 2 slot a is the only ch 2 renderer and nothing of its is stamped
        # after the kill (the late answer is stamped at its probe), so it went silent: the fallback picks it.
        self.assertEqual(reports[1]["renderer"], "ch 2 slot a")
        self.assertEqual(reports[1]["how"], "the only renderer with no lines after the kill")
        # K2g #1: both ch 1 renderers keep talking after the kill in this fixture, so it is unattributed.
        self.assertEqual(reports[0]["renderer"], None)
        # Without an unanswered line the stall window is the 250 ms before the kill.
        self.assertEqual(k2g.stall_window(k2g.K2g(0, T0 + 1400, "3", "42", "1"), []), (T0 + 1150, T0 + 1400))
        # A ch 2 line after the kill: no renderer went silent, so the K2g stays unattributed.
        lines.append("noplayout-renderer: diag ch 2 slot a active: second paints 5 probes 1 probe-paints 1 content-paints 4 probe-paint-max 1 begin-frames 60 last-paint 1 ms ago @%d" % (T0 + 21000))
        reports = k2g.k2g_reports(k2g.parse(lines))
        self.assertEqual(reports[1]["renderer"], None)
        self.assertEqual(reports[1]["verdict"], "unattributed: no unanswered probe within 400 ms before it and no renderer went silent")

    def test_long_task_table_and_count(self):
        run = k2g.parse(k2g.read_log(results_folder(tempfile.mkdtemp(prefix="k2g-"))))
        table, count = k2g.long_tasks(run, k2g.k2g_reports(run))
        self.assertEqual(count, 3, "320 ms longtask, 60 ms longtask and 300 ms loaf are all 50 ms or more")
        self.assertEqual([(t["renderer"], t["kind"], t["dur_ms"], t["k2g"]) for t in table],
                         [("ch 1 slot a", "longtask", 320.0, "K2g #1"), ("ch 2 slot a", "loaf", 300.0, "-")])
        self.assertEqual(table[1]["top_script"], "module-script:/graphics/pkg/y/main.js|-|/graphics/pkg/y/main.js:0=270.0(fl 3.0)")
        self.assertEqual(table[0]["during"], "aaaa1111:import,aaaa1111:graphic-load")

    def test_cadence_uses_active_seconds_only(self):
        run = k2g.parse(k2g.read_log(results_folder(tempfile.mkdtemp(prefix="k2g-"))))
        rows = {c["renderer"]: c for c in k2g.cadence(run)}
        self.assertEqual(set(rows), {"ch 1 slot a"}, "slot b is standby and ch 2 slot a has no second/cadence line")
        a = rows["ch 1 slot a"]
        self.assertEqual(a["active_seconds"], 3)
        self.assertEqual(a["paints"], (12, 20))
        self.assertEqual(a["probe_paints"], (9, 10))
        self.assertEqual(a["content_paints"], (2, 20))
        self.assertAlmostEqual(a["probe_ratio"], 10 / 12)
        self.assertEqual((a["cadence_windows"], a["rafs"], a["mutated_frames"]), (2, (110, 120), (25, 30)))
        self.assertEqual(k2g.p90([1, 2, 3, 4, 5, 6, 7, 8, 9, 10]), 9)
        self.assertEqual(k2g.p90([]), 0.0)

    def test_cadence_without_page_windows_or_paints_shows_dashes(self):
        run = k2g.parse(["noplayout-renderer: diag ch 3 slot a active: second paints 0 probes 0 probe-paints 0 content-paints 0 probe-paint-max 0 begin-frames 60 last-paint none @%d" % T0])
        row = k2g.cadence(run)[0]
        self.assertEqual((row["probe_ratio"], row["rafs"], row["mutated_frames"]), (None, None, None))
        self.assertIn("| ch 3 slot a | 1 | 0.0 / 0.0 | 0.0 / 0.0 | 0.0 / 0.0 | - | - | - |", k2g.render_markdown([{
            "folder": "x", "k2gs": [], "other_restarts": [], "long_tasks": [], "long_tasks_50ms": 0, "cadence": [row], "loads": [], "vm": None,
            "diag_lines": 1, "renderers": ["ch 3 slot a"]}]))

    def test_load_table(self):
        run = k2g.parse(k2g.read_log(results_folder(tempfile.mkdtemp(prefix="k2g-"))))
        rows = k2g.loads(run)
        self.assertEqual(rows, [{"at_ms": T0 + 1000, "renderer": "ch 1 slot a", "graphic": "bball-lineups", "inst": "aaaa1111", "cued": "1",
                                 "status": "200", "import_first": "yes", "manifest_ms": 12.0, "import_ms": 180.0, "graphic_load_ms": 95.0,
                                 "total_ms": 300.0, "first_raf": "+8.0"}])

    def test_gz_input_vm_summary_markdown_and_json(self):
        with tempfile.TemporaryDirectory(prefix="k2g-") as temp:
            folder = results_folder(temp, gz=True)
            result = k2g.analyze_folder(folder)
            self.assertEqual(len(result["k2gs"]), 2)
            self.assertEqual(result["vm"], {"samples": 3, "min_free_mib": 500.0, "max_compressed_mib": 781.25,
                                            "swapins_delta": 6, "swapouts_delta": 23, "pageouts_delta": 35})
            md, js = Path(temp) / "out.md", Path(temp) / "out.json"
            with redirect_stdout(io.StringIO()) as printed:
                code = k2g.main([str(folder), "--md", str(md), "--json", str(js)])
            self.assertEqual(code, 0)
            text = md.read_text()
            self.assertEqual(printed.getvalue().strip(), text.strip())
            for needle in ("# host-20261210T120000000000Z-show-api", "## K2g #1 @%d (Main, inc 3, probe 42)" % (T0 + 1400),
                           "**Verdict:** longtask 320.0 ms", "## K2g #2", "no page long task in the window",
                           "## Long tasks of 250 ms or more (3 of 50 ms or more in all)", "| ch 1 slot a | 3 | 12.0 / 20.0 | 9.0 / 10.0 | 2.0 / 20.0 | 0.83 | 110.0 / 120.0 | 25.0 / 30.0 |",
                           "| loaf | 300.0 | none | module-script:/graphics/pkg/y/main.js\\|-\\|/graphics/pkg/y/main.js:0=270.0(fl 3.0) | - |",
                           "| bball-lineups | aaaa1111 | 1 | 200 | yes | 180.0 | 95.0 | 300.0 | +8.0 |",
                           "min free 500 MiB, max compressed 781 MiB", "swapins +6, swapouts +23, pageouts +35"):
                self.assertIn(needle, text)
            self.assertEqual(json.loads(js.read_text())[0]["k2gs"][0]["renderer"], "ch 1 slot a")
            no_vm = results_folder(Path(temp) / "b", vm=False)
            self.assertIn("No `logs/vm.csv`", k2g.render_markdown([k2g.analyze_folder(no_vm)]))


if __name__ == "__main__":
    unittest.main()

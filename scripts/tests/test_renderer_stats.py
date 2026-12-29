"""Renderer log contract: format the actual Rust literals, then run the kit regexes.

The fixture is synthetic parser evidence, not a renderer/timing measurement.
Run: python3 -m unittest discover -s scripts/tests -v
"""
import ast
import json
from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[2]
FIXTURE = Path(__file__).with_name("fixtures") / "renderer-stats.log"
UTC = 1765000000000


def load_regex(name, attr):
    # s1a runs its CLI at import time. Read the exact re.compile assignment without
    # executing the CLI, changing argv, or maintaining a second copy of its regex.
    tree = ast.parse((ROOT / "scripts" / name).read_text())
    for node in tree.body:
        if isinstance(node, ast.Assign) and any(
            isinstance(target, ast.Name) and target.id == attr for target in node.targets
        ):
            assert isinstance(node.value, ast.Call)
            assert isinstance(node.value.func, ast.Attribute)
            assert isinstance(node.value.func.value, ast.Name)
            assert (node.value.func.value.id, node.value.func.attr) == ("re", "compile")
            return re.compile(ast.literal_eval(node.value.args[0]))
    raise AssertionError(f"missing regex {name}:{attr}")


def rust_literal(prefix):
    source = (ROOT / "crates/noplayout-renderer/src/main.rs").read_text()
    literal = re.search(r'"' + re.escape(prefix) + r'(?:[^"\\]|\\.)*"', source, re.S)
    if literal is None:
        raise AssertionError(f"missing production log literal: {prefix}")
    # Rust's backslash-newline removes the following indentation.
    return json.loads(re.sub(r'\\\n\s*', '', literal.group()))


def formatted_lines():
    template = rust_literal("noplayout-renderer: stats:")
    assert "late lines suppressed {} @{}" + chr(10) in template, "main stats suffix changed"
    stats = template.format(
        60, 0, 3, 10, 60, 120, 0, 900, 1, 0, 0, UTC,
        "b", "standby", "hint+ 0/0, hint0 10/1, fallback 1/0, probe 0/0", 9900, "off", 0, UTC,
        last_probe_seq=5,
    )
    preview = rust_literal("noplayout-renderer: preview stats:").format(30, 2, 15, 8, UTC)
    return stats, stats + preview


class RendererStatsTest(unittest.TestCase):
    def test_actual_renderer_formats_match_fixture_and_all_attribution_parsers(self):
        main, m4 = formatted_lines()
        self.assertEqual(m4, FIXTURE.read_text())
        for script, attr in [("s1a-attribute.py", "RE_RSTATS"),
                             ("d043-attribute.py", "STATS"),
                             ("pump-triggers.py", "STATS")]:
            rx = load_regex(script, attr)
            for shape, lines in [("main", main), ("M4", m4)]:
                with self.subTest(script=script, shape=shape):
                    matches = [rx.search(line) for line in lines.splitlines()]
                    self.assertEqual(sum(m is not None for m in matches), 1)
                    self.assertEqual(next(m for m in matches if m).groups()[-1], str(UTC))
                print(f"{script}:{attr} {shape}=MATCH")
        pump = load_regex("pump-triggers.py", "TRIG")
        for lines in [main, m4]:
            self.assertEqual(sum(pump.search(line) is not None for line in lines.splitlines()), 1)
        # Only an open preview adds a third line, before the single enqueue.
        source = (ROOT / "crates/noplayout-renderer/src/main.rs").read_text()
        block = source[source.index('let mut line = format!(\n                "noplayout-renderer: stats:'):]
        block = block[:block.index('if cef.has_program()')]
        self.assertIn('if preview_browser.is_some()', block)
        self.assertEqual(block.count('proto::stderr::global().record(line.into_bytes())'), 1)
        self.assertNotIn('write_all(', block)
        self.assertNotIn('stderr().lock()', block)
        self.assertIn('line.push_str(', block)


if __name__ == "__main__":
    unittest.main()

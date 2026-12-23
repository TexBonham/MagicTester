#!/usr/bin/env python3
"""Tests for annotate_failure.py. Run: python3 scripts/annotate_failure_tests.py"""

from __future__ import annotations

import subprocess
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("annotate_failure.py")

LIBTEST = """
running 3 tests
test game::a::passes ... ok
test game::a::fails ... FAILED
test game::b::fails_too ... FAILED

failures:

---- game::a::fails stdout ----

thread 'game::a::fails' panicked at crates/engine/src/game/a.rs:10:5:
assertion `left == right` failed
  left: 1
 right: 2

---- game::b::fails_too stdout ----

thread 'game::b::fails_too' panicked at crates/engine/src/game/b.rs:7:9:
100% wrong


failures:
    game::a::fails
    game::b::fails_too

test result: FAILED. 1 passed; 2 failed; 0 ignored
error: test failed, to rerun pass `-p phase-engine --lib`
"""

RUSTC = """   Compiling phase-engine v0.149.0
\x1b[1merror[E0308]\x1b[0m: mismatched types
  --> crates/engine/src/lib.rs:3:5
   |
3  |     1
   |     ^ expected `()`, found integer

error: could not compile `phase-engine` (lib) due to 1 previous error
"""


def run(output: str, code: int) -> subprocess.CompletedProcess[str]:
    child = f"import sys; sys.stdout.write({output!r}); sys.exit({code})"
    return subprocess.run(
        [sys.executable, str(SCRIPT), "Engine: tests", sys.executable, "-c", child],
        capture_output=True, text=True, check=False,
    )


def annotation(result: subprocess.CompletedProcess[str]) -> str:
    lines = [line for line in result.stdout.splitlines() if line.startswith("::")]
    assert len(lines) == 1, lines
    head = "::error title=Engine%3A tests::"
    assert lines[0].startswith(head), lines[0]
    return lines[0][len(head):].replace("%0A", "\n").replace("%25", "%")


class AnnotateFailure(unittest.TestCase):
    def test_success_adds_nothing(self) -> None:
        result = run("all good\n", 0)
        self.assertEqual((result.returncode, result.stdout), (0, "all good\n"))

    def test_names_the_failed_tests_and_what_they_printed(self) -> None:
        result = run(LIBTEST, 101)
        self.assertEqual(result.returncode, 101)
        text = annotation(result)
        self.assertTrue(text.startswith("Failed: game::a::fails, game::b::fails_too\n"), text)
        self.assertIn("a.rs:10:5:\nassertion `left == right` failed\n  left: 1\n right: 2", text)
        self.assertIn("b.rs:7:9:\n100% wrong", text)
        self.assertNotIn("passes", text)

    def test_shows_compiler_errors_with_their_place(self) -> None:
        text = annotation(run(RUSTC, 101))
        self.assertTrue(text.startswith("error[E0308]: mismatched types\n  --> crates/engine/src/lib.rs:3:5"), text)

    def test_falls_back_to_the_end_of_the_output(self) -> None:
        text = annotation(run("".join(f"line {i}\n" for i in range(100)), 2))
        self.assertTrue(text.startswith("line 60\n") and text.endswith("line 99"), text)

    def test_cuts_a_very_long_reason(self) -> None:
        text = annotation(run("x" * 50_000, 1))
        self.assertLess(len(text), 6100)
        self.assertTrue(text.endswith("[cut]"))

    def test_reports_a_command_that_a_signal_killed(self) -> None:
        child = "import os, signal; print('linking', flush=True); os.kill(os.getpid(), signal.SIGKILL)"
        result = subprocess.run(
            [sys.executable, str(SCRIPT), "Engine: tests", sys.executable, "-c", child],
            capture_output=True, text=True, check=False,
        )
        self.assertEqual(result.returncode, 1)
        self.assertEqual(annotation(result), "linking")


if __name__ == "__main__":
    unittest.main()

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

    # GitHub itself cuts at 4096 characters, always at the end.
    def test_keeps_the_end_of_very_long_output(self) -> None:
        text = annotation(run("x" * 50_000 + " the cause", 1))
        self.assertLessEqual(len(text), 4096)
        self.assertTrue(text.startswith("[cut]") and text.endswith(" the cause"), text[-40:])

    def test_keeps_the_start_of_a_long_list_of_errors(self) -> None:
        text = annotation(run("".join(f"error: number {i} {'x' * 200}\n\n" for i in range(100)), 101))
        self.assertLessEqual(len(text), 4096)
        self.assertTrue(text.startswith("error: number 0 ") and text.endswith("[cut]"), text[-40:])

    def test_reports_a_command_that_a_signal_killed(self) -> None:
        child = "import os, signal; print('linking', flush=True); os.kill(os.getpid(), signal.SIGKILL)"
        result = subprocess.run(
            [sys.executable, str(SCRIPT), "Engine: tests", sys.executable, "-c", child],
            capture_output=True, text=True, check=False,
        )
        self.assertEqual(result.returncode, 1)
        self.assertEqual(annotation(result), "linking")

    # A runner that shuts down, for lack of memory say, stops this script along with the command.
    def test_says_so_when_it_is_stopped_itself(self) -> None:
        child = "import os, time; print('linking', os.getpid(), flush=True); time.sleep(60)"
        with subprocess.Popen(
            [sys.executable, str(SCRIPT), "Engine: tests", sys.executable, "-c", child],
            stdout=subprocess.PIPE, text=True,
        ) as script:
            first = script.stdout.readline()
            script.terminate()
            rest = script.communicate(timeout=20)[0]
        self.assertEqual(script.returncode, 143)
        text = annotation(subprocess.CompletedProcess([], 143, first + rest, ""))
        self.assertTrue(text.startswith("Stopped from outside"), text)
        self.assertRegex(text, r"Memory: \d+\.\d of \d+\.\d GB available, swap: ")
        self.assertTrue(text.endswith(first.strip()), text)
        self.assertFalse(Path(f"/proc/{first.split()[1]}").exists(), "the command still runs")


if __name__ == "__main__":
    unittest.main()

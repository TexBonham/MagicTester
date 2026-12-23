#!/usr/bin/env python3
"""Run a command; if it fails, say why in one GitHub annotation.

A workflow run's log can only be read by someone signed in to GitHub, its
annotations by anyone. GitHub keeps ten of them for each step, so this prints
one: the compiler errors, or the failed tests with their panic messages, or
else the last lines of the output.

Usage: annotate_failure.py <title> <command> [argument ...]
"""

from __future__ import annotations

import re
import subprocess
import sys

LIMIT = 4000  # GitHub cuts an annotation at 4096 characters.
ANSI = re.compile(r"\x1b\[[0-9;]*m")


def compiler_errors(lines: list[str]) -> list[str]:
    """Each `error` of rustc, clippy, cargo or tsc, with the lines that place it."""
    found: list[str] = []
    for index, line in enumerate(lines):
        if re.match(r"error(\[\w+\])?: ", line) or re.search(r"\): error TS\d+", line):
            block = lines[index : index + 8]
            end = next((i for i, text in enumerate(block) if i and not text.strip()), len(block))
            found.append("\n".join(block[:end]))
    return found


def failed_tests(lines: list[str]) -> list[str]:
    """The names of libtest's failed tests, then what each one printed."""
    names = [m[1] for line in lines if (m := re.match(r"test (.+) \.\.\. FAILED$", line))]
    starts = [i for i, line in enumerate(lines) if re.match(r"---- .+ stdout ----$", line)]
    printed = []
    for start in starts:
        block = []
        for line in lines[start:]:
            if block and (line.startswith("---- ") or line == "failures:"):
                break
            block.append(line)
        printed.append("\n".join(block[:20]).strip())
    return ["Failed: " + ", ".join(names), *printed] if names else []


def reason(output: str) -> str:
    lines = ANSI.sub("", output).splitlines()
    if parts := failed_tests(lines) or compiler_errors(lines):
        text = "\n\n".join(parts)
        return text if len(text) <= LIMIT else text[:LIMIT] + "\n[cut]"
    text = "\n".join(lines[-40:])
    return text if len(text) <= LIMIT else "[cut]\n" + text[-LIMIT:]


def escape(text: str) -> str:
    return text.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")


def main() -> int:
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    title, command = sys.argv[1], sys.argv[2:]
    with subprocess.Popen(
        command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace"
    ) as process:
        output = []
        for line in process.stdout or ():
            print(line, end="", flush=True)
            output.append(line)
    if process.returncode:
        if output and not output[-1].endswith("\n"):
            print()  # An annotation has to start its own line.
        name = escape(title).replace(":", "%3A").replace(",", "%2C")
        print(f"::error title={name}::{escape(reason(''.join(output)))}", flush=True)
    # A command that a signal killed has a negative code.
    return process.returncode if process.returncode >= 0 else 1


if __name__ == "__main__":
    sys.exit(main())

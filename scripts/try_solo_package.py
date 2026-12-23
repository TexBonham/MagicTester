#!/usr/bin/env python3
"""Start the finished Windows download as a player does, and ask it for the app.

Runs on Windows, on the folder that will be offered for download: start.bat, the
app page, the card data and the health check, then a second start beside the
first, an older copy left open, and a start.bat that was never unzipped.

Usage: try_solo_package.py <package folder>
"""

from __future__ import annotations

import shutil
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path

ADDRESS = "http://localhost:5180"
# A program that Windows has never seen is scanned before it runs.
PATIENCE = 90


def start(folder: Path, log: Path) -> subprocess.Popen[bytes]:
    """What a double-click on start.bat does. Without a keyboard, `pause` says its words and goes on."""
    with log.open("wb") as output:
        return subprocess.Popen(
            ["cmd", "/c", str(folder / "start.bat")],
            stdin=subprocess.DEVNULL,
            stdout=output,
            stderr=subprocess.STDOUT,
        )


def get(path: str) -> bytes:
    with urllib.request.urlopen(ADDRESS + path, timeout=30) as answer:
        return answer.read()


def wait_until_it_answers(process: subprocess.Popen[bytes]) -> None:
    end = time.monotonic() + PATIENCE
    while True:
        try:
            health = get("/solo/health")
            break
        except (urllib.error.URLError, OSError) as error:
            if process.poll() is not None:
                sys.exit(f"start.bat ended with {process.returncode} before the app was there")
            if time.monotonic() > end:
                sys.exit(f"No answer after {PATIENCE} seconds: {error}")
            time.sleep(1)
    expect(health == b"solo-lab", f"/solo/health answered {health[:80]!r}")


def expect(holds: bool, otherwise: str) -> None:
    if not holds:
        sys.exit(otherwise)


def expect_start(folder: Path, log: Path, words: str, stays: bool) -> None:
    """A start that ends by itself, saying `words`, in a window that stays open to be read or closes."""
    start(folder, log).wait(timeout=PATIENCE)
    said = log.read_text(encoding="utf-8", errors="replace")
    expect(words in said, f"{folder.name}: expected {words!r}, got: {said}")
    paused = "Press any key" in said
    expect(paused == stays, f"{folder.name}: the window should {'stay' if stays else 'close'}: {said}")
    print(f"{folder.name}: {words}")


def main() -> int:
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    package = Path(sys.argv[1]).resolve()
    [cards] = (package / "app").glob("card-data-*.json")
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temporary:
        scratch = Path(temporary)
        log = scratch / "log.txt"

        # What Windows unpacks for a double-click on start.bat inside the zip.
        still_zipped = scratch / "still zipped"
        still_zipped.mkdir()
        shutil.copy(package / "start.bat", still_zipped)
        expect_start(still_zipped, log, "Unzip the whole folder first", stays=True)

        running = scratch / "running.txt"
        process = start(package, running)
        try:
            wait_until_it_answers(process)
            page = get("/")
            expect(page == (package / "app/index.html").read_bytes(), f"/ answered {page[:200]!r}")
            expect(get(f"/{cards.name}") == cards.read_bytes(), f"/{cards.name} is not the file")
            print(f"The app page and {cards.name} ({cards.stat().st_size / 1e6:.0f} MB) are served")

            expect_start(package, log, "The simulator is already running", stays=False)

            newer = scratch / "newer download"
            (newer / "app").mkdir(parents=True)
            for file in ("start.bat", "solo-lab.exe", "app/index.html"):
                shutil.copy(package / file, newer / file)
            (newer / "app/build.json").write_text('{"build":"another"}', encoding="utf-8")
            expect_start(newer, log, "An older copy is still running", stays=True)
        finally:
            print(running.read_text(encoding="utf-8", errors="replace"))
            subprocess.run(["taskkill", "/T", "/F", "/PID", str(process.pid)], check=False)
            process.wait(timeout=PATIENCE)
    return 0


if __name__ == "__main__":
    sys.exit(main())

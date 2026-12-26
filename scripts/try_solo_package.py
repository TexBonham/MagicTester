#!/usr/bin/env python3
"""Start the finished Windows download as a player does, and ask it for the app.

Runs on Windows, on the folder that will be offered for download: start.bat, the
app page, the card data and the health check, a short run of bot games, then a
second start beside the first, an older copy left open, and a start.bat that was
never unzipped.

Usage: try_solo_package.py <package folder>
"""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path
from typing import Any

ADDRESS = "http://localhost:5180"
# A program that Windows has never seen is scanned before it runs.
PATIENCE = 90
RUNS = "/solo/bots/runs"
GAMES = 12
# A bot game takes from half a second to a minute.
GAMES_PATIENCE = 600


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
    with urllib.request.urlopen(ADDRESS + path, timeout=PATIENCE) as answer:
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


def change(method: str, path: str, body: object = None, origin: str = ADDRESS) -> tuple[int, Any]:
    """The answer to a request that changes something, sent as the app sends it."""
    request = urllib.request.Request(
        ADDRESS + path,
        data=json.dumps(body).encode(),
        headers={"Origin": origin, "Content-Type": "application/json"},
        method=method,
    )
    try:
        with urllib.request.urlopen(request, timeout=PATIENCE) as answer:
            status, text = answer.status, answer.read()
    except urllib.error.HTTPError as error:
        status, text = error.code, error.read()
    is_json = text.startswith((b"{", b"["))
    return status, json.loads(text) if is_json else text.decode()


def settings(deck: dict[str, Any]) -> dict[str, Any]:
    """A run with this deck of a feed, which lists the commander among the other cards."""
    cards = [card["name"] for card in deck["main"] for _ in range(card["count"])]
    cards.remove(deck["name"])
    lands = ["Plains", "Island", "Swamp", "Mountain", "Forest"] * 20
    return {
        "deck_name": deck["name"],
        "deck_list": {
            "player": {"main_deck": cards, "commander": [deck["name"]]},
            "opponent": {"main_deck": lands[:99], "commander": ["Kenrith, the Returned King"]},
            "ai_difficulties": ["Passive"],
        },
        "games": GAMES,
    }


def try_bot_games(package: Path) -> None:
    """A run with a deck that comes with the app: play it, read it, watch a game of it, delete it."""
    feed = json.loads((package / "app/feeds/mtggoldfish-commander.json").read_text(encoding="utf-8"))
    # The feed is renewed every week, and a new card may not be playable yet.
    decks = [settings(deck) for deck in feed["decks"] if any(card["name"] == deck["name"] for card in deck["main"])]
    expect(bool(decks), "The feed has no deck with its commander")

    status, answer = change("POST", RUNS, decks[0], origin="https://example.com")
    expect(status == 403, f"Another website started a run: {status} {answer}")
    began = time.monotonic()
    for deck in decks:
        status, run = change("POST", RUNS, deck)
        if status != 400:
            break
        print(f"{deck['deck_name']} can't be played: {run}")
    expect(status == 201, f"The run was not started: {status} {run}")
    print(f"{run['deck_name']}: started after {time.monotonic() - began:.1f} seconds")

    kept = Path(os.environ["LOCALAPPDATA"], "MTG Solo Simulator", "bot-runs", run["id"])
    expect((kept / "run.json").is_file(), f"There is no run in {kept}")
    path = f"{RUNS}/{run['id']}"
    began = time.monotonic()
    end = began + GAMES_PATIENCE
    while (results := json.loads(get(path)))["header"]["state"] in ("LoadingCards", "Running"):
        expect(time.monotonic() < end, f"The games take too long: {results['header']}")
        time.sleep(0.1)
    took = time.monotonic() - began
    header, summary = results["header"], results["summary"]
    expect(header["state"] == "Done" and header["finished"] == GAMES, f"The run ended as {header}")
    expect(summary["games"] == GAMES and not summary["crashed"], f"Its results are {summary}")
    threads = json.loads(get("/solo/bots"))["threads"]
    endings = ", ".join(f"{game['ending']['type']} {game['ending'].get('turn', '')}".strip() for game in results["games"])
    print(f"{GAMES} games in {took:.1f} seconds on {threads} threads: {endings}")
    print(f"That is {took * min(threads, GAMES) / GAMES:.1f} seconds for a game on one thread")

    recording = json.loads(get(f"{path}/games/1/replay"))
    actions, log = recording["replay"]["actions"], recording["log"]
    expect(len(actions) == len(log) > 0, f"Game 1 has {len(actions)} actions and a log for {len(log)}")
    print(f"The replay of game 1 has {len(actions)} actions")

    status, answer = change("DELETE", path)
    listed = [run["id"] for run in json.loads(get(RUNS))]
    # Windows may keep the folder a moment longer, while its scanner looks at a file.
    gone = run["id"] not in listed and not (kept / "run.json").exists()
    expect(status == 204 and gone, f"The run is still there: {status} {answer}")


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
            try_bot_games(package)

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

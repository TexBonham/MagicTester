#!/usr/bin/env python3
"""Reading sheets from a run of `card_check play`: one sheet per card, in order of play rate.

    solo-card-sheets.py OUT.jsonl CARD_DATA COVERAGE.json RANKS.json DIR [--per 60] [--only NAMES]

A sheet holds the card's text, what the engine read in it and what happened at each table,
in about 5 KB. What happens at a table with nearly every card is left out, so it's worth
making the sheets from a run of many cards, and picking some of them with `--only` (a file
with a name a line). DIR/index.tsv says which card is where.
"""
import argparse
import collections
import json
import os
import re
import sys

# A line of so many of the games is the table's own doing. A small run can't tell.
COMMON = 0.25
ENOUGH_CARDS = 40
SAMPLE = 3000

# In characters. A card has about SHEET_LIMIT, of which the tables share what its text and
# its reading leave over.
SHEET_LIMIT = 5000
RAW_LIMIT = 1200
READ_LIMIT = 1000
LEAST_FOR_A_TABLE = 900
BOARD_LIMIT = 260
STEP_LIMIT = 420
ABILITY_LIMIT = 60

STEPS = {
    "PreCombatMain": "main 1", "PostCombatMain": "main 2", "BeginCombat": "combat",
    "DeclareAttackers": "attack", "DeclareBlockers": "block", "CombatDamage": "damage",
    "EndCombat": "end of combat", "End": "end step", "Upkeep": "upkeep", "Draw": "draw",
    "Untap": "untap", "Cleanup": "cleanup",
}
SYMBOLS = {"White": "W", "Blue": "U", "Black": "B", "Red": "R", "Green": "G", "Colorless": "C"}
NAME = re.compile(r"\*[^*/]+\*")
LINE = re.compile(r"^T(\d+) (\w+): (.*)$")
# Said twice by the engine, or by the line before.
ECHOES = re.compile(
    r" (?:is targeted by .*|commits a crime|moves from \w+ to Stack|enters Battlefield)$"
    r"| moves from Stack to (?:Battlefield|Graveyard)$"
    r"|^\? \w+ ManaPayment -> PassPriority$"
    r"|^\w+ activates ability: |^No blockers declared$|^Damage cleared from |^Turn \d+ "
)
# What happens to other permanents and hands in the course of every turn.
ROUTINE = {
    "Untap": re.compile(r"^[^*]* untapped$"),
    "DeclareAttackers": re.compile(r"^[^*]* tapped$"),
    "Cleanup": re.compile(r"^[^*]*(?:DiscardToHandSize| discards |from Hand to Graveyard)[^*]*$"),
}
PRICE = re.compile(r"(?<=casts \*) for \d+ mana$")
PAID = re.compile(r": Me casts \*.*\*( for \d+ mana)$")
PLAYED = re.compile(r"^> (?:(.*): )?(?:cast|played) from \w+$")
PLAYS = re.compile(r"^Me (?:casts|plays) (.*?)( for \d+ mana)?$")
MOVES = re.compile(r"^(.*) moves? (from \w+ to \w+)$")
LEAVES = re.compile(r"^(.*) moves from Battlefield to Graveyard$")
# What the card does at a table when nothing about it is special.
USUAL = {
    "attacks": re.compile(r"\*[^*]+\* attacks "),
    "blocks": re.compile(r"\*[^*]+\* blocks "),
    "is blocked": re.compile(r" blocks \*[^*]+\*$"),
    "destroyed": re.compile(r"\*[^*]+\* is destroyed"),
}
# Who attacks or blocks stands in the next line of the log.
ANSWERS = re.compile(r": \? \w+ Declare(?:Attackers|Blockers) -> ")
DROPPED_KEYS = {"description", "kind", "target_prompt", "printed_clause"}


def slim(value):
    """The card's data without what is empty or stands in the text."""
    if isinstance(value, dict):
        slimmed = {key: slim(item) for key, item in value.items() if key not in DROPPED_KEYS}
        return {key: item for key, item in slimmed.items() if item not in (None, False, [], {}, "")}
    if isinstance(value, list):
        return [slim(item) for item in value]
    return value


def cut(text, limit):
    return text if len(text) <= limit else text[: limit - 4].rstrip() + " ..."


def tree(items, depth=0):
    lines = []
    for item in items:
        details = "; ".join(f"{name}: {value}" for name, value in item.get("details", []))
        lines.append(
            "  " * depth
            + f"- {item['category']} {item['label']}"
            + (f" ({details})" if details else "")
            + ("" if item.get("supported", True) else " NOT SUPPORTED")
        )
        lines += tree(item.get("children", []), depth + 1)
    return lines


def rows(board):
    return [f"+ {row}" for row in board["new"]] + [f"- {row}" for row in board["gone"]]


def changes(board, common):
    """The rows that this card brought about. Whether something is tapped the log says."""
    new, gone = (
        [row.replace(", tapped", "") for row in board[side] if f"{sign} {row}" not in common]
        for side, sign in (("new", "+"), ("gone", "-"))
    )
    for row in list(new):
        if row in gone:
            new.remove(row)
            gone.remove(row)
    return [f"+ {row}" for row in new] + [f"- {row}" for row in gone]


def starred_only(line):
    """The line without the tested card's name and price, to compare the games of all cards."""
    return PRICE.sub("", NAME.sub("*", line))


def common_lines(records):
    """For each table the lines and rows that a quarter of its games have, whatever the card."""
    counts = collections.defaultdict(collections.Counter)
    games = collections.Counter()
    for record in records:
        for table, game in record["tables"].items():
            if "crashed" in game:
                continue
            games[table] += 1
            told = {starred_only(line) for line in game["log"]}
            for board in game["boards"]:
                told.update(rows(board))
            counts[table].update(told)
    return {
        table: {line for line, count in counts[table].items() if count >= COMMON * number}
        if number >= ENOUGH_CARDS
        else set()
        for table, number in games.items()
    }


def completed(said, text):
    """Whether the line says of a card what the check just said, that it's played. What was
    paid for it then goes to the first of the two."""
    plays = PLAYS.match(text)
    if not plays:
        return False
    for line in reversed(said):
        played = PLAYED.match(line[0])
        # The check names every card but the tested one, which the log puts into stars.
        if played and (plays[1] == played[1] if played[1] else plays[1].startswith("*")):
            line[0] += plays[2] or ""
            return True
    return False


def told(log, common):
    """The log without the common lines, those of the same step in one line. And the turns in
    which the card did what nearly every card does at this table."""
    steps = []
    usual = {}
    for line in log:
        match = LINE.match(line)
        turn, step, text = match.groups() if match else ("", "", line)
        place = f"T{turn} {STEPS.get(step, step)}"
        if steps and steps[-1][0] == place and completed(steps[-1][1], text):
            continue
        if starred_only(line) in common or ANSWERS.search(line):
            for name, pattern in USUAL.items():
                if not text.startswith("?") and pattern.search(text):
                    usual.setdefault(name, []).append(turn)
            continue
        if ECHOES.search(text) or (step in ROUTINE and ROUTINE[step].search(text)):
            continue
        if text.startswith("> "):
            text = cut(text, ABILITY_LIMIT)
        if not steps or steps[-1][0] != place:
            steps.append((place, []))
        said = steps[-1][1]
        # It's destroyed or sacrificed, so where it goes is clear.
        leaver = LEAVES.match(said[-1][0]) if said else None
        if leaver and text in (f"{leaver[1]} is destroyed", f"Me sacrifices {leaver[1]}", f"Foe sacrifices {leaver[1]}"):
            said.pop()
        moves = MOVES.match(text)
        others = MOVES.match(said[-1][0]) if moves and said else None
        if said and said[-1][0] == text:
            said[-1][1] += 1
        elif others and others[2] == moves[2]:
            said[-1] = [f"{others[1]}, {moves[1]} move {moves[2]}", 1]
        else:
            said.append([text, 1])
    lines = [
        f"{place}: " + " / ".join(text if times == 1 else f"{text} (x{times})" for text, times in said)
        for place, said in steps
    ]
    return lines, "; ".join(f"{name} T{', T'.join(turns)}" for name, turns in usual.items())


def shortened(lines, limit):
    """All lines if they fit, else first those with the card in them."""
    if sum(len(line) + 1 for line in lines) <= limit:
        return lines
    kept, room = set(), limit
    for wanted in (lambda line: "*" in line or "> " in line, lambda line: True):
        for index, line in enumerate(lines):
            line = cut(line, STEP_LIMIT)
            if index not in kept and wanted(line) and len(line) + 1 <= room:
                kept.add(index)
                room -= len(line) + 1
    result = []
    for index, line in enumerate(lines):
        if index in kept:
            result.append(cut(line, STEP_LIMIT))
        elif not result or result[-1] != "...":
            result.append("...")
    return result


def table_text(name, game, common, limit):
    if "crashed" in game:
        return [f"### {name}: CRASHED: {cut(game['crashed'], 400)}"]
    used = "; ".join(f"{times}x {cut(text, 60)}" for text, times in game["abilities_used"].items())
    fired = "; ".join(f"{times}x {cut(text, 60)}" for text, times in game["triggers_fired"].items())
    steps, usual = told(game["log"], common)
    paid = next(filter(None, map(PAID.search, game["log"])), None) if " cast" in f" {game['how']}" else None
    lines = [
        f"### {name}: {game['how']}{paid[1] if paid else ''}, ended: {game['stop']}, card then in {game['zone_at_end']}"
        + (f"; as usual {usual}" if usual else "")
        + (f"; used {used}" if used else "")
        + (f"; fired {fired}" if fired else "")
    ]
    board_lines = []
    for board in game["boards"][1:]:
        changed = changes(board, common)
        # The numbers of the players only at the end: the log tells how they came about.
        if board["when"] == "end":
            board_lines.append(f"[end] {board['players']}")
        if changed:
            board_lines.append(cut(f"[{board['when']}] " + "; ".join(changed), BOARD_LIMIT))
    room = limit - sum(len(line) + 1 for line in lines + board_lines)
    lines += shortened(steps, max(room, 300))
    return lines + board_lines


def value(number):
    return "*" if number is None else str(number.get("value", "*"))


def mana(cost):
    if cost.get("type") != "Cost":
        return "no mana cost"
    shards = [SYMBOLS.get(str(shard), str(shard)) for shard in cost.get("shards", [])]
    generic = [str(cost["generic"])] if cost.get("generic") or not shards else []
    return "{" + "}{".join(generic + shards) + "}"


def sheet(record, face, read, rank, common):
    kind = face["card_type"]
    types = " ".join(kind["supertypes"] + kind["core_types"])
    if kind["subtypes"]:
        types += " - " + " ".join(kind["subtypes"])
    size = f" {value(face['power'])}/{value(face['toughness'])}" if face.get("power") else ""
    for name in ("loyalty", "defense"):
        size += f" {name} {face[name]}" if face.get(name) else ""
    layout = f" | {face['layout']} face {face.get('face_index', 0) + 1}" if face.get("layout") else ""
    raw = {
        name: slim(face[name])
        for name in (
            "keywords", "abilities", "triggers", "static_abilities", "replacements",
            "modal", "additional_cost", "casting_restrictions", "casting_options",
        )
        if face.get(name)
    }
    # A card without abilities has no details.
    details = read.get("parse_details", []) if read else []
    reading = "\n".join(tree(details)) if read else "(not in the coverage report)"
    lines = [
        f"## {face['name']} | {types}{size} | {mana(face['mana_cost'])}{layout} | play rank {rank}",
        "TEXT:",
        face.get("oracle_text") or "(none)",
        "READ AS:" + ("" if read is None or read["supported"] else " (NOT SUPPORTED)"),
        cut(reading, READ_LIMIT),
    ]
    if raw:
        lines.append("RAW: " + cut(json.dumps(raw, separators=(",", ":"), ensure_ascii=False), RAW_LIMIT))
    room = SHEET_LIMIT - sum(len(line) + 1 for line in lines)
    limit = max(room // max(1, len(record["tables"])), LEAST_FOR_A_TABLE)
    for table, game in record["tables"].items():
        lines += table_text(table, game, common.get(table, set()), limit)
    return "\n".join(lines) + "\n\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for name in ("out", "card_data", "coverage", "ranks", "dir"):
        parser.add_argument(name)
    parser.add_argument("--per", type=int, default=60)
    parser.add_argument("--only")
    args = parser.parse_args()

    with open(args.card_data, encoding="utf-8") as file:
        faces = json.load(file)
    with open(args.coverage, encoding="utf-8") as file:
        read = {card["card_name"].lower(): card for card in json.load(file)["cards"]}
    with open(args.ranks, encoding="utf-8") as file:
        ranks = {name.lower(): rank for name, rank in json.load(file).items()}
    wanted = None
    if args.only:
        with open(args.only, encoding="utf-8") as file:
            wanted = {line.strip().lower() for line in file if line.strip()}

    # A run of all cards is too big for the memory: only the places of its lines are kept.
    places, sample = [], []
    with open(args.out, "rb") as file:
        size = os.path.getsize(args.out)
        step = 1
        while True:
            place = file.tell()
            line = file.readline()
            if not line:
                break
            if not places:
                step = max(1, size // max(1, len(line)) // SAMPLE)
            record = json.loads(line) if len(places) % step == 0 else None
            if record and len(sample) < SAMPLE:
                sample.append(record)
            card = record["card"] if record else json.loads(line[8 : line.index(b',"tables"')])
            places.append((card, place))
        common = common_lines(sample)
        del sample

        chosen = [(card, place) for card, place in places if wanted is None or card.lower() in wanted]
        unknown = [card for card, _ in chosen if card.lower() not in faces]
        chosen = [(card, place) for card, place in chosen if card.lower() in faces]
        last = 10**7
        chosen.sort(key=lambda item: (ranks.get(item[0].lower(), last), item[0]))

        os.makedirs(args.dir, exist_ok=True)
        with open(os.path.join(args.dir, "index.tsv"), "w", encoding="utf-8") as index:
            for start in range(0, len(chosen), args.per):
                name = f"sheets-{start // args.per + 1:03}.md"
                with open(os.path.join(args.dir, name), "w", encoding="utf-8") as sheets:
                    for card, place in chosen[start : start + args.per]:
                        file.seek(place)
                        rank = ranks.get(card.lower())
                        record = json.loads(file.readline())
                        sheets.write(sheet(record, faces[card.lower()], read.get(card.lower()), rank, common))
                        index.write(f"{name}\t{rank}\t{card}\n")
    print(f"{len(chosen)} sheets in {args.dir}")
    if unknown:
        print(f"{len(unknown)} cards aren't in the card file: {', '.join(unknown[:20])}", file=sys.stderr)


if __name__ == "__main__":
    main()

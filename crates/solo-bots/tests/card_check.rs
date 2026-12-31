//! Single cards at the prepared tables, and two runs compared.
//!
//! Every card is a real one of the engine's committed fixture, tested or helping.

// As in phase-ai: the proof that a `GameState` is `Send` exceeds the default of 128.
#![recursion_limit = "512"]

// Of the module that all tests of this crate share, only the card file is needed here.
#[allow(dead_code)]
mod common;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::Duration;

use engine::database::CardDatabase;
use solo_bots::card_check::compare::{compare, records, Findings, Strangers};
use solo_bots::card_check::lanes::{Patience, Run};
use solo_bots::card_check::table::helper_cards;
use solo_bots::card_check::{CardRecord, Checker, Game, Played, TableKind};
use tempfile::TempDir;

const TESTED: [&str; 55] = [
    "Elvish Visionary",
    "Cancel",
    "Pithing Needle",
    "Coat of Arms",
    "Adaptive Automaton",
    "Prodigal Pyromancer",
    "Doomed Traveler",
    "Delver of Secrets",
    "Insectile Aberration",
    "Akki Lavarunner",
    "Tok-Tok, Volcano Born",
    "Fire",
    "Ice",
    "Commit",
    "Memory",
    "Bonecrusher Giant",
    "Stomp",
    "Terramorphic Expanse",
    "Think Twice",
    "Reckless Impulse",
    "Misthollow Griffin",
    "Edgar Markov",
    "Smuggler's Copter",
    "Loxodon Warhammer",
    "Healing Salve",
    "Kozilek's Channeler",
    "Gigantosaurus",
    "Ajani's Pridemate",
    "Lightning Rift",
    "Wayward Servant",
    "Elvish Vanguard",
    "Lunarch Veteran",
    "Luminous Phantom",
    "Tavern Ruffian",
    "Tavern Smasher",
    "Accursed Witch",
    "Infectious Curse",
    "Brisela, Voice of Nightmares",
    // The other side of a helper.
    "Awakened Skyclave",
    "Blaze",
    "Chimeric Staff",
    "Vicious Rivalry",
    "Drannith Stinger",
    "Ghost-Lit Raider",
    "Ancestral Vision",
    "Kozilek, the Great Distortion",
    "Peregrine Drake",
    "Mana Skimmer",
    "Colossus of Sardia",
    "Claustrophobia",
    "Isleback Spawn",
    "Chain of Smog",
    "Concession Stand",
    "Censor",
    "Candelabra of Tawnos",
];

struct Cards {
    _dir: TempDir,
    file: PathBuf,
    checker: Checker,
}

fn cards() -> &'static Cards {
    static CARDS: OnceLock<Cards> = OnceLock::new();
    CARDS.get_or_init(|| {
        let names: Vec<&str> = helper_cards().into_iter().chain(TESTED).collect();
        let (dir, file) = common::card_file(&names);
        Cards {
            checker: Checker::open(&file, &TableKind::ALL).expect("the tables can be set"),
            file,
            _dir: dir,
        }
    })
}

fn play(card: &str, kind: TableKind) -> Game {
    match cards().checker.play(card, kind) {
        Played::Game(game) => {
            assert!(
                game.stop == "end" || game.stop.starts_with("game over"),
                "{card} at the {kind} table: {}\n{}",
                game.stop,
                game.log.join("\n")
            );
            *game
        }
        Played::Crashed { crashed } => panic!("{card} at the {kind} table: {crashed}"),
    }
}

/// The lines of the log that say this.
fn lines<'a>(game: &'a Game, text: &str) -> Vec<&'a str> {
    game.log
        .iter()
        .map(String::as_str)
        .filter(|line| line.contains(text))
        .collect()
}

#[track_caller]
fn assert_logged(game: &Game, text: &str) {
    assert!(
        !lines(game, text).is_empty(),
        "nothing says {text:?} in\n{}",
        game.log.join("\n")
    );
}

#[test]
fn an_enters_trigger_fires_at_every_table() {
    for kind in TableKind::ALL {
        let game = play("Elvish Visionary", kind);
        assert!(game.cast);
        assert_eq!(game.how, "cast from Hand");
        assert!(
            game.triggers_fired.values().sum::<u32>() >= 1,
            "{kind}: {:?}",
            game.triggers_fired
        );
        assert_logged(&game, "*Elvish Visionary* moves from Stack to Battlefield");
    }
}

#[test]
fn a_counterspell_finds_a_spell_at_the_hostile_table() {
    let game = play("Cancel", TableKind::Hostile);
    assert!(game.cast);
    assert_logged(&game, "Hill Giant is targeted by *Cancel*");

    assert_eq!(game.zone_at_end, "Graveyard");
    assert!(
        lines(&game, "Hill Giant moves from Stack to Battlefield").is_empty(),
        "the giant was countered\n{}",
        game.log.join("\n")
    );
}

#[test]
fn five_mana_of_one_color_are_there_and_the_log_says_what_was_paid() {
    let game = play("Gigantosaurus", TableKind::Willing);
    assert_logged(&game, "Me casts *Gigantosaurus* for 5 mana");
}

/// The answer to a question about a number, as the log writes it.
fn numbers(game: &Game, answer: &str) -> Vec<u32> {
    lines(game, answer)
        .iter()
        .filter_map(|line| line.rsplit(' ').next()?.parse().ok())
        .collect()
}

#[test]
fn an_x_is_paid_at_every_table() {
    for (kind, wanted) in [
        (TableKind::Willing, 10..=20),
        (TableKind::Hostile, 3..=3),
        (TableKind::Rich, 1..=1),
    ] {
        let game = play("Blaze", kind);
        assert_logged(&game, "Me casts *Blaze* for ");
        let chosen = numbers(&game, "ChooseXValue -> X = ");
        assert!(!chosen.is_empty(), "{kind}: {:#?}", game.log);
        assert!(chosen.iter().all(|x| wanted.contains(x)), "{chosen:?}");

        let game = play("Chimeric Staff", kind);
        assert!(!game.abilities_used.is_empty(), "{kind}: {:#?}", game.log);
        assert!(
            lines(&game, "CancelCast").is_empty(),
            "{kind}: {:#?}",
            game.log
        );
    }
}

/// All of my life would be the most, and the end of the game.
#[test]
fn an_x_that_is_paid_in_life_leaves_me_alive() {
    let game = play("Vicious Rivalry", TableKind::Willing);
    assert_eq!(numbers(&game, "ChooseXValue -> X = "), [5]);
    assert_logged(&game, "Me casts *Vicious Rivalry*");
}

#[test]
fn a_card_with_an_ability_in_the_hand_comes_to_the_hostile_table_too() {
    for (card, how) in [
        ("Drannith Stinger", "cast from Hand"),
        ("Ghost-Lit Raider", "cast from Hand"),
        ("Barren Moor", "played from Hand"),
    ] {
        let game = play(card, TableKind::Hostile);
        assert_eq!(game.how, how, "{card}: {:#?}", game.log);
        assert_logged(&game, &format!("*{card}* moves from Battlefield"));
        // The other copy went for its ability.
        let thrown = format!("*{card}* moves from Hand to Graveyard");
        assert_eq!(lines(&game, &thrown).len(), 1, "{card}: {:#?}", game.log);
        assert_eq!(game.refused, Vec::<String>::new(), "{card}");
    }
    // One that answers a spell of Foe's is cast at that moment.
    let game = play("Censor", TableKind::Hostile);
    assert_eq!(game.how, "cast from Hand");
    assert_logged(&game, "Hill Giant is targeted by *Censor*");
}

/// Exiled with four time counters it never gets onto the stack in the time of a game.
#[test]
fn a_card_that_only_used_an_ability_in_the_hand_was_not_cast() {
    for kind in TableKind::ALL {
        let game = play("Ancestral Vision", kind);
        assert_logged(&game, "*Ancestral Vision* moves from Hand to Exile");
        assert!(!game.cast, "{kind}: {}", game.how);
    }
}

/// "Counter target spell with mana value X": without a spell to counter the engine offers nothing.
#[test]
fn an_ability_without_a_target_is_not_tried() {
    let game = play("Kozilek, the Great Distortion", TableKind::Willing);
    assert!(game.cast);
    assert_eq!(lines(&game, "CancelCast"), Vec::<&str>::new());
    assert!(game.abilities_used.is_empty(), "{:?}", game.abilities_used);
    assert_eq!(game.refused, Vec::<String>::new());
}

#[test]
fn the_log_says_which_lands_an_effect_untaps() {
    let game = play("Peregrine Drake", TableKind::Willing);
    // Two of its five mana came from an artifact.
    assert_logged(&game, "T9 PreCombatMain: 3 lands of Me untapped: ");
    // What pays for a spell and what untaps in every turn is worth no word.
    for kind in TableKind::ALL {
        let game = play("Elvish Visionary", kind);
        for words in [" lands of ", " land of ", "stays tapped"] {
            assert_eq!(lines(&game, words), Vec::<&str>::new());
        }
    }
}

#[test]
fn the_log_says_what_does_not_untap() {
    let game = play("Colossus of Sardia", TableKind::Willing);
    assert_logged(&game, "T13 Untap: stays tapped: *Colossus of Sardia*");
    let game = play("Claustrophobia", TableKind::Willing);
    assert!(
        lines(&game, "T10 Untap: stays tapped: ").len() == 1,
        "{:#?}",
        game.log
    );
    // Its damage to Foe taps a land, which stays tapped for a turn.
    let game = play("Mana Skimmer", TableKind::Willing);
    assert_logged(
        &game,
        "T11 CombatDamage: 1 land of Foe tapped by *Mana Skimmer*: ",
    );
    assert_logged(&game, "T12 Untap: stays tapped: 1 land of Foe (");
}

#[test]
fn a_planned_spell_takes_no_target_that_it_cannot_have() {
    let game = play("Isleback Spawn", TableKind::Hostile);
    assert_eq!(lines(&game, "refused"), Vec::<&str>::new());
    assert_logged(&game, "> *Isleback Spawn* can't be the target of ");
}

/// Each copy of it asks for the next one.
#[test]
fn somebody_who_is_asked_the_same_again_and_again_says_no() {
    for kind in TableKind::ALL {
        let game = play("Chain of Smog", kind);
        assert!(lines(&game, "OptionalEffectChoice -> yes").len() < 20);
    }
}

#[test]
fn a_card_that_asks_for_a_card_name_gets_one() {
    for kind in TableKind::ALL {
        let game = play("Pithing Needle", kind);
        assert!(game.cast);
        assert!(game.prompts.iter().any(|prompt| prompt == "NamedChoice"));
        assert_eq!(
            lines(&game, "NamedChoice -> ").len(),
            if kind == TableKind::Hostile { 2 } else { 1 }
        );
    }
}

/// The list of creature types comes from the card file: without it nothing shares a type.
#[test]
fn a_tribal_card_sees_the_other_creatures_of_a_type() {
    let game = play("Coat of Arms", TableKind::Rich);
    let after = &game.boards[1];
    assert_eq!(after.when, "after");
    // Two Warriors, an Elf and a Goblin, and Foe's Goblin is a Warrior too.
    assert!(
        after
            .new
            .iter()
            .any(|row| row.starts_with("Me: Elvish Warrior 4/5")),
        "{:#?}",
        after.new
    );

    let game = play("Adaptive Automaton", TableKind::Rich);
    assert_logged(&game, "NamedChoice -> ");
    let after = &game.boards[1];
    assert!(!after.new.is_empty(), "nobody shares the chosen type");
}

/// Life gained, a card cycled, another Zombie and another Elf.
#[test]
fn the_rich_table_does_what_many_cards_wait_for() {
    for card in [
        "Ajani's Pridemate",
        "Lightning Rift",
        "Wayward Servant",
        "Elvish Vanguard",
    ] {
        let game = play(card, TableKind::Rich);
        assert!(!game.triggers_fired.is_empty(), "{card}");
    }
}

#[test]
fn a_back_face_comes_as_its_card_lets_it() {
    // Cast from the graveyard for its disturb cost.
    let game = play("Luminous Phantom", TableKind::Willing);
    assert_eq!(game.how, "cast from Graveyard");
    let after = &game.boards[1].new;
    assert!(
        after
            .iter()
            .any(|row| row.starts_with("Me: Luminous Phantom")),
        "{after:#?}"
    );
    // By day it would be the other face.
    let game = play("Tavern Smasher", TableKind::Willing);
    assert_logged(&game, "Tavern Smasher* attacks Foe");
    // It has to enter attached to a player.
    let game = play("Infectious Curse", TableKind::Willing);
    assert_eq!(game.how, "put onto the battlefield");
    // In Foe's turns 10, 12 and 14; the one after the last turn doesn't count.
    let fired: Vec<u32> = game.triggers_fired.values().copied().collect();
    assert_eq!(fired, [3], "{:#?}", game.log);
    // Nobody can cast the result of a meld.
    let game = play("Brisela, Voice of Nightmares", TableKind::Willing);
    assert_eq!(game.how, "put onto the battlefield");
    assert_logged(&game, "*Brisela, Voice of Nightmares* attacks Foe");
}

#[test]
fn foe_kills_the_card_and_blocks_it_at_the_hostile_table() {
    let game = play("Doomed Traveler", TableKind::Hostile);
    assert_eq!(
        lines(
            &game,
            "*Doomed Traveler* moves from Battlefield to Graveyard"
        )
        .len(),
        2
    );
    assert!(
        game.triggers_fired.values().sum::<u32>() == 2,
        "{:?}",
        game.triggers_fired
    );
    let game = play("Kozilek's Channeler", TableKind::Hostile);
    assert_logged(&game, "blocks *Kozilek's Channeler*");
}

#[test]
fn an_ability_is_used_once_a_turn_and_the_creature_still_attacks() {
    let game = play("Prodigal Pyromancer", TableKind::Willing);
    let uses: u32 = game.abilities_used.values().sum();
    assert!((2..=4).contains(&uses), "{:?}", game.abilities_used);
    assert_logged(&game, "*Prodigal Pyromancer* attacks Foe");
}

#[test]
fn equipment_and_vehicles_get_a_creature() {
    let game = play("Loxodon Warhammer", TableKind::Willing);
    assert_logged(&game, "*Loxodon Warhammer* becomes attached to");
    // Where the types count, it goes to a creature that shares one with another.
    let game = play("Loxodon Warhammer", TableKind::Rich);
    let first = lines(&game, "*Loxodon Warhammer* becomes attached to")[0];
    assert!(
        first.contains("Elvish Warrior") || first.contains("Goblin Piker"),
        "{first}"
    );
    let game = play("Smuggler's Copter", TableKind::Willing);
    assert_logged(&game, "*Smuggler's Copter* attacks Foe");
    assert!(game.triggers_fired.values().sum::<u32>() >= 1);
}

#[test]
fn a_land_is_played() {
    let game = play("Terramorphic Expanse", TableKind::Willing);
    assert_eq!(game.how, "played from Hand");
    assert_logged(&game, "Me plays *Terramorphic Expanse*");
}

#[test]
fn every_face_comes_to_the_table() {
    for (face, how, line) in [
        (
            "Insectile Aberration",
            "put onto the battlefield",
            "Insectile Aberration",
        ),
        (
            "Tok-Tok, Volcano Born",
            "put onto the battlefield",
            "Tok-Tok, Volcano Born",
        ),
        ("Ice", "cast from Hand", "Me casts *Ice*"),
        ("Fire", "cast from Hand", "Me casts *Fire*"),
        ("Memory", "cast from Graveyard", "Me casts *Memory*"),
        ("Stomp", "cast from Hand", "Me casts *Stomp*"),
        (
            "Bonecrusher Giant",
            "cast from Hand",
            "Me casts *Bonecrusher Giant*",
        ),
    ] {
        let game = play(face, TableKind::Willing);
        assert_eq!(game.how, how, "{face}");
        assert_logged(&game, line);
    }
    let game = play("Insectile Aberration", TableKind::Willing);
    let after = &game.boards[1].new;
    assert!(
        after
            .iter()
            .any(|row| row.starts_with("Me: Insectile Aberration 3/2 [Flying]")),
        "{after:#?}"
    );
    let game = play("Tok-Tok, Volcano Born", TableKind::Willing);
    let after = &game.boards[1].new;
    assert!(
        after
            .iter()
            .any(|row| row.starts_with("Me: Tok-Tok, Volcano Born 2/2")),
        "{after:#?}"
    );
}

#[test]
fn the_rich_table_uses_the_other_zones_that_a_text_allows() {
    let game = play("Think Twice", TableKind::Rich);
    assert_logged(&game, "> cast from Graveyard");
    let game = play("Misthollow Griffin", TableKind::Rich);
    assert_logged(&game, "> cast from Exile");
    let game = play("Edgar Markov", TableKind::Rich);
    assert_eq!(game.how, "cast from Command");
    // A card whose text says nothing of the kind has no copy lying around.
    let game = play("Elvish Visionary", TableKind::Rich);
    assert_eq!(lines(&game, "> cast from").len(), 1);
}

/// It lends two cards until the end of my next turn, so the game goes on until then.
#[test]
fn cards_that_the_card_lends_from_exile_are_played() {
    let lent = TableKind::ALL.map(|kind| {
        let game = play("Reckless Impulse", kind);
        lines(&game, " from Exile").len()
    });
    assert!(lent.iter().sum::<usize>() > 0, "{lent:?}");
}

#[test]
fn each_table_takes_another_mode() {
    for (kind, mode) in [
        (TableKind::Willing, "mode 1"),
        (TableKind::Hostile, "mode 2"),
    ] {
        let game = play("Healing Salve", kind);
        assert_logged(&game, &format!("ModeChoice -> {mode}"));
    }
}

#[test]
fn an_unknown_card_is_a_result_and_a_missing_helper_an_error() {
    let played = cards().checker.play("No Such Card", TableKind::Willing);
    assert!(matches!(played, Played::Crashed { .. }), "{played:?}");

    let (_dir, file) = common::card_file(&["Plains", "Elvish Visionary"]);
    let problem = Checker::open(&file, &TableKind::ALL)
        .err()
        .expect("the tables can't be set");
    assert!(problem.contains("Hill Giant"), "{problem}");
    let missing: Vec<&str> = problem.split([',', ':']).map(str::trim).collect();
    assert!(missing.contains(&"Snow-Covered Plains"), "{problem}");
    assert!(!missing.contains(&"Plains"), "{problem}");
}

/// Plays the list with the program itself, as somebody at the screen would.
fn run(dir: &Path, names: &[&str], threads: usize) -> String {
    let list = dir.join("names.txt");
    std::fs::write(&list, names.join("\n")).expect("write the names");
    let out = dir.join(format!("out-{threads}.jsonl"));
    let status = Command::new(env!("CARGO_BIN_EXE_card_check"))
        .arg("play")
        .args([&cards().file, &list, &out])
        .args(["--threads", &threads.to_string()])
        .status()
        .expect("the program starts");
    assert!(status.success(), "{status}");
    std::fs::read_to_string(out).expect("the program wrote a file")
}

fn read(run: &str) -> impl Iterator<Item = Result<CardRecord, String>> + '_ {
    records(run.as_bytes())
}

fn compared(old: &str, new: &str, strangers: Strangers) -> (usize, String) {
    let mut text = String::new();
    let different = compare(
        || Ok(old.as_bytes()),
        || Ok(new.as_bytes()),
        strangers,
        |block| {
            text.push_str(block);
            text.push('\n');
        },
    )
    .expect("both runs can be read");
    (different, text)
}

#[test]
fn the_same_cards_play_the_same_way_whatever_the_threads_do() {
    let dir = tempfile::tempdir().expect("a folder");
    let names = [
        "Smuggler's Copter",
        "Cancel",
        "No Such Card",
        "Pithing Needle",
        "Prodigal Pyromancer",
        "Coat of Arms",
    ];
    let one = run(dir.path(), &names, 1);
    let again = run(dir.path(), &names, 1);
    let two = run(dir.path(), &names, 2);
    assert!(one == again, "two runs with one thread differ");
    assert!(one == two, "one and two threads differ");
    let order: Vec<String> = read(&one).map(|record| record.unwrap().card).collect();
    assert_eq!(order, names);

    let (different, text) = compared(&one, &two, Strangers::Counted);
    assert_eq!(different, 0, "{text}");
    assert_eq!(text.lines().count(), 1, "{text}");

    // A few cards that were played again, against the run of all of them.
    let few: String = one
        .lines()
        .skip(3)
        .map(|line| line.to_string() + "\n")
        .collect();
    let (different, text) = compared(&one, &few, Strangers::Counted);
    assert_eq!(different, 0, "{text}");
    assert_eq!(
        text.trim(),
        "0 of 3 cards play differently; 3 only in the old run, 0 only in the new one"
    );
    let (_, text) = compared(&one, &few, Strangers::Named);
    assert!(
        text.starts_with("Cancel\n  only in the old run\n"),
        "{text}"
    );
}

#[test]
fn the_comparison_names_the_card_the_table_and_the_first_other_line() {
    let record = |card: &str| CardRecord {
        card: card.to_string(),
        tables: [(TableKind::Rich, cards().checker.play(card, TableKind::Rich))].into(),
    };
    let same = record("Healing Salve");
    let old = record("Elvish Visionary");
    let mut new = old.clone();
    let Some(Played::Game(game)) = new.tables.get_mut(&TableKind::Rich) else {
        panic!("a game");
    };
    game.log[2] = "something else".to_string();
    game.log.truncate(4);
    let write = |records: &[&CardRecord]| {
        records
            .iter()
            .map(|record| serde_json::to_string(record).expect("a line") + "\n")
            .collect::<String>()
    };
    let (old, new) = (write(&[&same, &old]), write(&[&same, &new]));
    let (different, text) = compared(&old, &new, Strangers::Counted);
    assert_eq!(different, 1);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "Elvish Visionary");
    assert!(lines[1].starts_with("  rich, old: "), "{text}");
    assert_eq!(lines[2], "  rich, new: something else");
    assert!(text.contains("1 of 2 cards play differently"), "{text}");
    assert!(!text.contains("Healing Salve"), "{text}");
}

#[test]
fn the_findings_name_what_never_happened() {
    let dir = tempfile::tempdir().expect("a folder");
    let run = run(
        dir.path(),
        &["Elvish Visionary", "Cancel", "No Such Card"],
        2,
    );
    let database = CardDatabase::from_export(&cards().file).expect("the cards can be read");
    let findings = Findings::of(read(&run), &database).expect("the run can be read");
    assert_eq!(findings.cards, 3);
    assert_eq!(findings.crashed.len(), 3, "{:?}", findings.crashed);
    assert_eq!(findings.stuck, Vec::<String>::new());
    assert_eq!(findings.never_cast, Vec::<String>::new());
    assert_eq!(findings.trigger_never_fired, Vec::<String>::new());
    assert_eq!(findings.offered_then_refused, Vec::<String>::new());
}

/// The findings of one game at the willing table, as if it were a run.
fn findings_of(card: &str, game: Game) -> Findings {
    let record = CardRecord {
        card: card.to_string(),
        tables: [(TableKind::Willing, Played::Game(Box::new(game)))].into(),
    };
    let database = CardDatabase::from_export(&cards().file).expect("the cards can be read");
    Findings::of([Ok(record)].into_iter(), &database).expect("a run")
}

#[test]
fn the_findings_name_what_was_offered_and_then_refused() {
    let card = "Kozilek, the Great Distortion";
    let mut game = play(card, TableKind::Willing);
    // As the log of a game calls an ability that the engine took back.
    let refused = "Discard a card with mana value X: no legal target";
    game.refused.push(refused.to_string());
    let findings = findings_of(card, game);
    assert_eq!(findings.never_cast, Vec::<String>::new());
    assert_eq!(findings.ability_never_used.len(), 1);
    assert_eq!(
        findings.offered_then_refused,
        [format!("{card} (willing): {refused}")]
    );
    // Used from the hand is not cast, and the list says so.
    let card = "Ancestral Vision";
    let findings = findings_of(card, play(card, TableKind::Willing));
    assert_eq!(
        findings.never_cast,
        [format!("{card}, only ability 2 from Hand")]
    );
    assert_eq!(findings.offered_then_refused, Vec::<String>::new());
}

#[test]
fn a_trigger_without_a_text_is_found_again() {
    let card = "Concession Stand";
    let mut game = play(card, TableKind::Willing);
    game.triggers_fired.clear();
    let findings = findings_of(card, game.clone());
    assert_eq!(findings.trigger_never_fired.len(), 1);
    // As the log of a game calls it.
    let fired = ("a trigger without a text".to_string(), 1);
    game.triggers_fired.extend([fired]);
    let findings = findings_of(card, game);
    assert_eq!(findings.trigger_never_fired, Vec::<String>::new());
}

#[test]
fn a_game_with_too_many_steps_is_stuck() {
    let checker = Checker::open(&cards().file, &[TableKind::Willing])
        .expect("the table can be set")
        .with_most_steps(20);
    let Played::Game(game) = checker.play("Elvish Visionary", TableKind::Willing) else {
        panic!("a game");
    };
    assert!(
        game.stop.starts_with("stuck: no end after 20 steps, at "),
        "{}",
        game.stop
    );
}

/// A stand-in for the program, and the three cards that it "plays". `start` and `bad` are
/// what it does at its start and at the card Bad.
#[cfg(unix)]
fn run_of_a_stand_in(start: &str, bad: &str) -> Vec<CardRecord> {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().expect("a folder");
    let program = dir.path().join("lane.sh");
    std::fs::write(
        &program,
        format!(
            "#!/bin/sh\ncd {}\n{start}\necho ready\n\
             while IFS='\t' read -r tables card; do\n\
             [ \"$card\" = Bad ] && {bad}\n\
             echo \"{{\\\"card\\\":\\\"$card\\\",\\\"tables\\\":{{}}}}\"\ndone\n",
            dir.path().display()
        ),
    )
    .expect("write the program");
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    let run = Run {
        program: &program,
        card_data: Path::new("cards"),
        kinds: &[TableKind::Willing],
        threads: 1,
        patience: Patience {
            hangs: Duration::from_secs(2),
            pause: Duration::from_millis(10),
        },
    };
    let mut out = Vec::new();
    run.play(&["One", "Bad", "Two"].map(String::from), &mut out)
        .expect("the run goes on");
    let out = String::from_utf8(out).expect("text");
    let records: Vec<CardRecord> = read(&out).map(|record| record.expect("a line")).collect();
    let order: Vec<&str> = records.iter().map(|record| record.card.as_str()).collect();
    assert_eq!(order, ["One", "Bad", "Two"]);
    records
}

#[cfg(unix)]
fn crash_of(record: &CardRecord) -> &str {
    match record.tables.get(&TableKind::Willing) {
        Some(Played::Crashed { crashed }) => crashed,
        _ => panic!("{record:?}"),
    }
}

#[cfg(unix)]
#[test]
fn a_card_that_takes_its_process_down_costs_nothing_but_itself() {
    let records = run_of_a_stand_in("", "exit 3");
    let crashed = crash_of(&records[1]);
    assert!(crashed.contains("the process died"), "{crashed}");
}

#[cfg(unix)]
#[test]
fn a_card_that_never_comes_back_is_ended_by_the_clock() {
    // In place of the shell, so that ending the process ends the sleep too.
    let records = run_of_a_stand_in("", "exec sleep 60");
    assert_eq!(crash_of(&records[1]), "no answer from the engine for 2 s");
}

#[cfg(unix)]
#[test]
fn a_process_that_cannot_start_again_costs_no_run() {
    // The first start works, and so does every one from the fifth on.
    let start = "echo >> starts; n=$(wc -l < starts); [ $n -gt 1 ] && [ $n -lt 5 ] && exit 1";
    let records = run_of_a_stand_in(start, "exit 3");
    let crashed = crash_of(&records[1]);
    assert!(crashed.contains("no process to play it"), "{crashed}");
    assert!(records[2].tables.is_empty(), "{:?}", records[2]);
}

//! Winds of Abandon, and the cards that share a fault with it: "for each creature destroyed this
//! way, its controller ..." is that creature's own controller, so each player gets one for each
//! permanent they lost. An overloaded spell hits each of them, and the rest of its text stays.

use std::collections::BTreeSet;

use engine::game::scenario::{GameRunner, P0, P1};
use engine::game::scheduled_events::resolve_events;
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::card_type::Supertype;
use engine::types::counter::CounterType;
use engine::types::events::{GameEvent, PlayerActionKind};
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::ManaType::{self, Black, Blue, Green, Red, White};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::scheduled_event::{EventAim, EventStage, EventTiming, ScheduledEventRequest};
use engine::types::zones::Zone;

use crate::support::deck_play::{
    activate, cast, cast_until, library, pass_until, power_toughness, reloaded, settle,
    settle_until, tapped, zone, Answers, Table,
};
use crate::support::shared_card_db;

const P2: PlayerId = PlayerId(2);
const PLAYERS: [PlayerId; 3] = [P0, P1, P2];

/// The names of the tokens that each player controls, in player order.
fn tokens(runner: &GameRunner) -> [Vec<&str>; 3] {
    PLAYERS.map(|player| {
        let state = runner.state();
        state
            .battlefield
            .iter()
            .map(|id| &state.objects[id])
            .filter(|object| object.is_token && object.controller == player)
            .map(|object| object.name.as_str())
            .collect()
    })
}

fn each_player<T>(runner: &GameRunner, value: impl Fn(&GameRunner, PlayerId) -> T) -> [T; 3] {
    PLAYERS.map(|player| value(runner, player))
}

fn hand(runner: &GameRunner, player: PlayerId) -> usize {
    runner.state().players[usize::from(player.0)].hand.len()
}

fn life(runner: &GameRunner, player: PlayerId) -> i32 {
    runner.state().players[usize::from(player.0)].life
}

/// Who was asked, for each prompt of this kind.
fn asked(answers: &Answers, prompt: &str) -> Vec<PlayerId> {
    answers
        .asked
        .iter()
        .filter(|asked| asked.prompt == prompt)
        .map(|asked| asked.player)
        .collect()
}

/// Submits the answer, and tells who shuffled their library after it.
fn act(runner: &mut GameRunner, action: GameAction) -> Vec<PlayerId> {
    let result = runner
        .act(action.clone())
        .unwrap_or_else(|error| panic!("{action:?} was refused: {error:?}"));
    result
        .events
        .iter()
        .filter_map(|event| match event {
            GameEvent::PlayerPerformedAction {
                player_id,
                action: PlayerActionKind::ShuffledLibrary,
                ..
            } => Some(*player_id),
            _ => None,
        })
        .collect()
}

/// A board where P0 has one, P1 has two and P2 has one of what the spell in P0's hand hits.
struct Board {
    table: Table,
    spell: ObjectId,
    /// In player order: P0's, P1's two, P2's.
    permanents: Vec<ObjectId>,
}

impl Board {
    fn new(
        spell: &str,
        mana: &[(ManaType, usize)],
        [mine, first, second, last]: [&str; 4],
    ) -> Self {
        let mut table = Table::new(3);
        let spell = table.hand(P0, spell);
        let permanents = [(P0, mine), (P1, first), (P1, second), (P2, last)]
            .map(|(player, name)| table.battlefield(player, name))
            .to_vec();
        table.mana(P0, mana);
        Board {
            table,
            spell,
            permanents,
        }
    }
    /// P1's two and P2's one.
    fn opposing(&self) -> Vec<ObjectId> {
        self.permanents[1..].to_vec()
    }
}

const CREATURES: [&str; 4] = ["Runeclaw Bear", "Grizzly Bears", "Hill Giant", "Craw Wurm"];
const ARTIFACTS: [&str; 4] = ["Sol Ring", "Sol Ring", "Mind Stone", "Sol Ring"];

#[test]
fn each_controller_gets_a_token_for_each_of_their_own() {
    // Card, mana, board, aimed at P1's and P2's permanents, and the token.
    let cases = [
        ("March of Souls", (White, 5), CREATURES, false, "Spirit"),
        (
            "Rampage of the Clans",
            (Green, 4),
            ARTIFACTS,
            false,
            "Centaur",
        ),
        ("Curse of the Swine", (Blue, 5), CREATURES, true, "Boar"),
        (
            "Descent of the Dragons",
            (Red, 6),
            CREATURES,
            true,
            "Dragon",
        ),
        ("Hour of Need", (Blue, 7), CREATURES, true, "Sphinx"),
        ("Terastodon", (Green, 8), ARTIFACTS, true, "Elephant"),
    ];
    for (card, mana, names, aimed, token) in cases {
        let board = Board::new(card, &[mana], names);
        let lost = if aimed {
            board.opposing()
        } else {
            board.permanents.clone()
        };
        let mut runner = board.table.start();
        let mut answers = Answers {
            x: 3,
            accept: true,
            ..Answers::targeting(if aimed { &lost } else { &[] })
        };
        cast(&mut runner, board.spell, &mut answers);
        assert!(
            lost.iter()
                .all(|id| zone(&runner, *id) != Zone::Battlefield),
            "{card}"
        );
        let mine = if aimed { vec![] } else { vec![token] };
        assert_eq!(
            tokens(&runner),
            [mine, vec![token, token], vec![token]],
            "{card}"
        );
    }
}

#[test]
fn a_destroyed_token_counts_for_its_controller() {
    // The second March of Souls destroys the Spirits of the first.
    let mut board = Board::new("March of Souls", &[(White, 10)], CREATURES);
    let again = board.table.hand(P0, "March of Souls");
    let mut runner = board.table.start();
    cast(&mut runner, board.spell, &mut Answers::default());
    let first = runner.state().battlefield.clone();
    cast(&mut runner, again, &mut Answers::default());
    assert!(first
        .iter()
        .all(|id| !runner.state().battlefield.contains(id)));
    assert_eq!(
        tokens(&runner),
        [vec!["Spirit"], vec!["Spirit", "Spirit"], vec!["Spirit"]]
    );
}

#[test]
fn a_stolen_creature_pays_its_last_controller() {
    let mut board = Board::new("March of Souls", &[(White, 5), (Red, 3)], CREATURES);
    let treason = board.table.hand(P0, "Act of Treason");
    let stolen = board.permanents[1];
    let mut runner = board.table.start();
    cast(&mut runner, treason, &mut Answers::targeting(&[stolen]));
    cast(&mut runner, board.spell, &mut Answers::default());
    assert_eq!(
        tokens(&runner),
        [vec!["Spirit", "Spirit"], vec!["Spirit"], vec!["Spirit"]],
        "the token goes to the player who controlled it, not to its owner"
    );
}

#[test]
fn a_board_of_mixed_owners_pays_the_last_controllers() {
    // P0's bear goes to P1, and P1's bears and P2's wurm change places.
    let mut board = Board::new(
        "March of Souls",
        &[(White, 8), (Blue, 8), (Red, 8)],
        CREATURES,
    );
    let offering = board.table.hand(P0, "Harmless Offering");
    let exchange = board.table.hand(P0, "Switcheroo");
    let [bear, bears, giant, wurm] = [0, 1, 2, 3].map(|index| board.permanents[index]);
    let mut runner = board.table.start();
    let mut answers = Answers {
        targets: vec![TargetRef::Player(P1), TargetRef::Object(bear)],
        ..Default::default()
    };
    cast(&mut runner, offering, &mut answers);
    cast(
        &mut runner,
        exchange,
        &mut Answers::targeting(&[bears, wurm]),
    );
    let controllers = [bear, bears, giant, wurm].map(|id| runner.state().objects[&id].controller);
    assert_eq!(controllers, [P1, P2, P1, P1]);

    cast(&mut runner, board.spell, &mut Answers::default());
    assert_eq!(tokens(&runner), [vec![], vec!["Spirit"; 3], vec!["Spirit"]]);
    for (owner, id) in [(P0, bear), (P1, bears), (P1, giant), (P2, wurm)] {
        let graveyard = &runner.state().players[usize::from(owner.0)].graveyard;
        assert!(
            graveyard.contains(&id),
            "{id:?} is in its owner's graveyard"
        );
    }
}

#[test]
fn only_what_was_destroyed_counts() {
    // An indestructible creature stays, so its controller gets nothing for it.
    let names = [
        "Runeclaw Bear",
        "Grizzly Bears",
        "Darksteel Myr",
        "Craw Wurm",
    ];
    let board = Board::new("March of Souls", &[(White, 5)], names);
    let mut runner = board.table.start();
    cast(&mut runner, board.spell, &mut Answers::default());
    assert_eq!(zone(&runner, board.permanents[2]), Zone::Battlefield);
    assert_eq!(
        tokens(&runner),
        [vec!["Spirit"], vec!["Spirit"], vec!["Spirit"]]
    );
}

#[test]
fn martyrs_cry_draws_for_each_controller() {
    let names = [
        "Silvercoat Lion",
        "Silvercoat Lion",
        "Serra Angel",
        "Silvercoat Lion",
    ];
    let mut board = Board::new("Martyr's Cry", &[(White, 2)], names);
    let green = board.table.battlefield(P1, "Grizzly Bears");
    for player in PLAYERS {
        board.table.library(player, &["Shock"; 4]);
    }
    let mut runner = board.table.start();
    cast(&mut runner, board.spell, &mut Answers::default());
    assert!(board
        .permanents
        .iter()
        .all(|id| zone(&runner, *id) == Zone::Exile));
    assert_eq!(zone(&runner, green), Zone::Battlefield);
    assert_eq!(each_player(&runner, hand), [1, 2, 1]);
}

// ---------------------------------------------------------------------------------------------
// Winds of Abandon
// ---------------------------------------------------------------------------------------------

/// In each library: a nonland card on top, two basic lands, a nonbasic land, a basic land.
const LIBRARY: [&str; 5] = ["Shock", "Forest", "Island", "Taiga", "Plains"];
/// Where the basic lands are in it.
const BASICS: [usize; 3] = [1, 2, 4];

/// A game with Winds of Abandon in P0's hand.
struct Winds {
    runner: GameRunner,
    spell: ObjectId,
    creatures: Vec<ObjectId>,
    libraries: [Vec<ObjectId>; 3],
}

impl Winds {
    fn new(creatures: [&str; 4]) -> Self {
        let mut board = Board::new("Winds of Abandon", &[(White, 6)], creatures);
        let libraries = PLAYERS.map(|player| board.table.library(player, &LIBRARY));
        Winds {
            runner: board.table.start(),
            spell: board.spell,
            creatures: board.permanents,
            libraries,
        }
    }
    fn basics(&self, player: PlayerId) -> Vec<ObjectId> {
        BASICS
            .iter()
            .map(|&index| self.libraries[usize::from(player.0)][index])
            .collect()
    }
    /// Which of the creatures are in exile. The others are on the battlefield.
    fn exiled(&self) -> Vec<bool> {
        self.creatures
            .iter()
            .map(|id| match zone(&self.runner, *id) {
                Zone::Exile => true,
                Zone::Battlefield => false,
                other => panic!("{id:?} is in {other:?}"),
            })
            .collect()
    }
    /// The cards that came out of each player's library. All of them are on the battlefield,
    /// tapped, and under that player's control.
    fn fetched(&self) -> [Vec<ObjectId>; 3] {
        PLAYERS.map(|player| {
            let fetched: Vec<ObjectId> = self.libraries[usize::from(player.0)]
                .iter()
                .copied()
                .filter(|card| zone(&self.runner, *card) != Zone::Library)
                .collect();
            for land in &fetched {
                assert_eq!(zone(&self.runner, *land), Zone::Battlefield);
                assert!(tapped(&self.runner, *land), "the land enters tapped");
                assert_eq!(self.runner.state().objects[land].controller, player);
            }
            fetched
        })
    }
}

#[test]
fn winds_of_abandon_exiles_one_creature_and_its_controller_searches_once() {
    let mut winds = Winds::new(CREATURES);
    let land = winds.basics(P1)[0];
    let mut answers = Answers {
        picks: vec![land],
        ..Answers::targeting(&winds.creatures[2..3])
    };
    cast(&mut winds.runner, winds.spell, &mut answers);
    assert_eq!(winds.exiled(), [false, false, true, false]);
    assert_eq!(asked(&answers, "SearchChoice"), [P1]);
    assert_eq!(winds.fetched(), [vec![], vec![land], vec![]]);
}

#[test]
fn overloaded_winds_of_abandon_lets_each_controller_search_for_each_creature() {
    // The spell hits hexproof creatures too, because it has no target.
    let mut winds = Winds::new([CREATURES[0], CREATURES[1], CREATURES[2], "Slippery Bogle"]);
    let mut answers = Answers {
        alternative: true,
        ..Default::default()
    };
    cast_until(&mut winds.runner, winds.spell, "SearchChoice", &mut answers);
    assert_eq!(
        winds.exiled(),
        [false, true, true, true],
        "\"you don't control\""
    );

    // P1 searches twice and P2 once. The game is saved and loaded before each answer.
    let (first, second) = (winds.basics(P1), winds.basics(P2));
    let mut shuffled = Vec::new();
    for (player, offered, taken) in [
        (P1, first.clone(), first[2]),
        (P1, first[..2].to_vec(), first[0]),
        (P2, second.clone(), second[1]),
    ] {
        winds.runner = reloaded(&winds.runner);
        match &winds.runner.state().waiting_for {
            WaitingFor::SearchChoice {
                player: searcher,
                cards,
                count,
                ..
            } => {
                let cards: BTreeSet<ObjectId> = cards.iter().copied().collect();
                assert_eq!((*searcher, *count), (player, 1));
                assert_eq!(cards, offered.into_iter().collect(), "basic lands only");
            }
            other => panic!("{player:?} searches, not {other:?}"),
        }
        shuffled.extend(act(
            &mut winds.runner,
            GameAction::SelectCards { cards: vec![taken] },
        ));
    }
    assert!(matches!(
        winds.runner.state().waiting_for,
        WaitingFor::Priority { .. }
    ));
    assert_eq!(
        winds.fetched(),
        [vec![], vec![first[0], first[2]], vec![second[1]]]
    );
    assert_eq!(shuffled, [P1, P1, P2]);
}

#[test]
fn overloaded_winds_of_abandon_spares_the_player_who_finds_nothing() {
    // P1 finds nothing for its second creature; P2's search still comes.
    let mut winds = Winds::new(CREATURES);
    let lands = [winds.basics(P1)[1], winds.basics(P2)[0]];
    let mut answers = Answers {
        alternative: true,
        ..Answers::picking(&lands)
    };
    cast(&mut winds.runner, winds.spell, &mut answers);
    assert_eq!(asked(&answers, "SearchChoice"), [P1, P1, P2]);
    assert_eq!(winds.fetched(), [vec![], vec![lands[0]], vec![lands[1]]]);
}

#[test]
fn overloaded_winds_of_abandon_does_nothing_to_the_casters_own_creatures() {
    let mut table = Table::new(3);
    let spell = table.hand(P0, "Winds of Abandon");
    let mine = table.battlefield(P0, "Runeclaw Bear");
    let own = table.library(P0, &LIBRARY);
    table.mana(P0, &[(White, 6)]);
    let mut runner = table.start();
    let mut answers = Answers {
        alternative: true,
        ..Answers::picking(&own)
    };
    cast(&mut runner, spell, &mut answers);
    assert_eq!(zone(&runner, mine), Zone::Battlefield);
    assert_eq!(asked(&answers, "SearchChoice"), []);
    assert_eq!(library(&runner, P0).len(), LIBRARY.len());
}

/// "After my turn 1, an opponent casts Winds of Abandon": the player's board goes, and the player
/// searches once for each creature.
#[test]
fn winds_of_abandon_as_an_event_against_the_players_board() {
    let mut table = Table::new(2);
    let creatures = [
        table.battlefield(P0, "Grizzly Bears"),
        table.battlefield(P0, "Hill Giant"),
    ];
    let theirs = table.battlefield(P1, "Craw Wurm");
    let lands = table.library(
        P0,
        &["Shock", "Shock", "Shock", "Forest", "Island", "Plains"],
    );
    let others = table.library(P1, &["Plains"; 6]);
    let mut runner = table.start();
    let request = ScheduledEventRequest {
        after_turn: 1,
        card: "Winds of Abandon".to_string(),
        aim: EventAim::BestTarget,
        timing: EventTiming::OwnTurn,
    };
    let state = runner.state_mut();
    state.players[0].turns_taken = 1;
    state.scheduled_events = resolve_events(shared_card_db().expect("the fixture"), &[request])
        .into_iter()
        .collect();

    // The opponent's first main phase: the card and its mana are there.
    let mut answers = Answers::picking(&lands[3..5]);
    pass_until(&mut runner, Phase::End, &mut answers);
    pass_until(&mut runner, Phase::PreCombatMain, &mut answers);
    let (caster, card) = match &runner.state().scheduled_events[0].stage {
        EventStage::Dealt { caster, card, .. } => (*caster, *card),
        other => panic!("the event is not dealt: {other:?}"),
    };
    assert_eq!(caster, P1);
    answers.alternative = true;
    cast(&mut runner, card, &mut answers);

    assert_eq!(creatures.map(|id| zone(&runner, id)), [Zone::Exile; 2]);
    assert_eq!(zone(&runner, theirs), Zone::Battlefield);
    assert_eq!(asked(&answers, "SearchChoice"), [P0, P0]);
    for land in &lands[3..5] {
        assert_eq!(zone(&runner, *land), Zone::Battlefield);
        assert!(tapped(&runner, *land));
    }
    assert!(others[1..]
        .iter()
        .all(|card| zone(&runner, *card) == Zone::Library));
}

// ---------------------------------------------------------------------------------------------
// "Its controller may", "unless they pay"
// ---------------------------------------------------------------------------------------------

const NONBASICS: [&str; 4] = ["Taiga", "Taiga", "Badlands", "Taiga"];

#[test]
fn each_lands_controller_decides_for_that_land() {
    // P0 searches, P1 searches for its first land only, and P2 doesn't.
    let decisions = [(P0, true), (P1, true), (P1, false), (P2, false)];
    for (card, mana, enters_tapped) in [
        ("From the Ashes", (Red, 4), false),
        ("Wave of Vitriol", (Green, 7), true),
    ] {
        let mut board = Board::new(card, &[mana], NONBASICS);
        let basic = board.table.battlefield(P2, "Plains");
        let libraries = PLAYERS.map(|player| board.table.library(player, &LIBRARY));
        let mut runner = board.table.start();
        let mut answers = Answers::default();
        cast_until(
            &mut runner,
            board.spell,
            "OptionalEffectChoice",
            &mut answers,
        );
        let mut shuffled = Vec::new();
        for (player, accept) in decisions {
            // The game is saved and loaded before each decision.
            runner = reloaded(&runner);
            assert_eq!(runner.waiting_for_kind(), "OptionalEffectChoice", "{card}");
            assert_eq!(runner.state().waiting_for.acting_player(), Some(player));
            shuffled.extend(act(
                &mut runner,
                GameAction::DecideOptionalEffect { accept },
            ));
            if accept {
                assert_eq!(runner.waiting_for_kind(), "SearchChoice", "{card}");
                assert_eq!(runner.state().waiting_for.acting_player(), Some(player));
                let cards = vec![libraries[usize::from(player.0)][BASICS[0]]];
                shuffled.extend(act(&mut runner, GameAction::SelectCards { cards }));
            }
        }
        settle(&mut runner, &mut answers);
        assert!(
            board
                .permanents
                .iter()
                .all(|id| zone(&runner, *id) == Zone::Graveyard),
            "{card}"
        );
        assert_eq!(zone(&runner, basic), Zone::Battlefield, "{card}");
        for (player, cards) in PLAYERS.into_iter().zip(&libraries) {
            for (index, &land) in cards.iter().enumerate() {
                let found = index == BASICS[0] && player != P2;
                let expected = if found {
                    Zone::Battlefield
                } else {
                    Zone::Library
                };
                assert_eq!(zone(&runner, land), expected, "{card}, {player:?}");
                assert_eq!(tapped(&runner, land), found && enters_tapped, "{card}");
            }
        }
        shuffled.sort_unstable();
        assert_eq!(shuffled, [P0, P1], "{card}: \"each player who searched\"");
    }
}

/// What a player does with the search for one of their lands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Search {
    Finds,
    TakesNothing,
    /// The library has no basic land, so there is nothing to choose.
    NothingThere,
    Declined,
}

/// "Then each player who searched their library this way shuffles": once, after the last land, and
/// whatever its controller does.
#[test]
fn each_searcher_shuffles_once_after_the_last_land() {
    use self::Search::{Declined, Finds, NothingThere, TakesNothing};
    let lands = [
        (P1, "Taiga"),
        (P1, "Badlands"),
        (P1, "Taiga"),
        (P2, "Taiga"),
        (P2, "Badlands"),
    ];
    // What each land's controller does, P2's library, and who has searched.
    let with_basics: &[&str] = &LIBRARY;
    let without_basics: &[&str] = &["Shock", "Taiga"];
    let cases = [
        ([Finds; 5], with_basics, vec![P1, P2]),
        (
            [Finds, Finds, Finds, Finds, TakesNothing],
            with_basics,
            vec![P1, P2],
        ),
        (
            [Finds, Finds, Finds, NothingThere, NothingThere],
            without_basics,
            vec![P1, P2],
        ),
        (
            [Finds, Declined, Finds, Finds, Declined],
            with_basics,
            vec![P1, P2],
        ),
        (
            [Finds, Finds, Declined, Declined, Declined],
            with_basics,
            vec![P1],
        ),
        ([Declined; 5], with_basics, vec![]),
    ];
    // All shuffles of all cases, so that a failure shows each of them.
    let mut shuffles = Vec::new();
    let mut expected = Vec::new();
    for (card, mana) in [
        ("From the Ashes", (Red, 4)),
        ("Wave of Vitriol", (Green, 7)),
    ] {
        for (searches, library_of_p2, searchers) in &cases {
            let mut table = Table::new(3);
            let spell = table.hand(P0, card);
            for (player, land) in lands {
                table.battlefield(player, land);
            }
            table.library(P1, &LIBRARY);
            table.library(P2, library_of_p2);
            table.mana(P0, &[mana]);
            let mut runner = table.start();
            let mut answers = Answers::default();
            cast_until(&mut runner, spell, "OptionalEffectChoice", &mut answers);
            let mut shuffled = Vec::new();
            for ((player, _), search) in lands.into_iter().zip(searches) {
                assert_eq!(runner.waiting_for_kind(), "OptionalEffectChoice", "{card}");
                assert_eq!(runner.state().waiting_for.acting_player(), Some(player));
                shuffled.extend(act(
                    &mut runner,
                    GameAction::DecideOptionalEffect {
                        accept: *search != Declined,
                    },
                ));
                let offered = match &runner.state().waiting_for {
                    WaitingFor::SearchChoice { cards, .. } => cards.to_vec(),
                    _ => vec![],
                };
                let chooses = matches!(search, Finds | TakesNothing);
                assert_eq!(!offered.is_empty(), chooses, "{card}, {search:?}");
                if chooses {
                    let taken = usize::from(*search == Finds);
                    let cards = offered.into_iter().take(taken).collect();
                    shuffled.extend(act(&mut runner, GameAction::SelectCards { cards }));
                }
            }
            assert_eq!(runner.waiting_for_kind(), "Priority", "{card}");
            assert!(runner.state().stack.is_empty(), "{card}");
            shuffled.sort_unstable();
            shuffles.push((card, *searches, shuffled));
            expected.push((card, *searches, searchers.clone()));
        }
    }
    assert_eq!(shuffles, expected);
}

#[test]
fn stench_of_evil_hits_each_lands_controller_unless_they_pay() {
    let mut board = Board::new("Stench of Evil", &[(Black, 4)], ["Plains"; 4]);
    board.table.mana(P2, &[(Blue, 2)]);
    let mut runner = board.table.start();
    let before = each_player(&runner, life);
    let mut answers = Answers::default();
    cast_until(&mut runner, board.spell, "UnlessPayment", &mut answers);
    for (player, pay) in [(P0, false), (P1, false), (P1, false), (P2, true)] {
        settle_until(&mut runner, "UnlessPayment", &mut answers);
        runner = reloaded(&runner);
        assert_eq!(runner.state().waiting_for.acting_player(), Some(player));
        act(&mut runner, GameAction::PayUnlessCost { pay });
    }
    settle(&mut runner, &mut answers);
    let after = each_player(&runner, life);
    let lost = [0, 1, 2].map(|player| before[player] - after[player]);
    assert_eq!(lost, [1, 2, 0], "P2 pays for its one land");
    // The caster chooses which land goes next, as long as there are two left.
    assert_eq!(asked(&answers, "MemberOrderChoice"), [P0; 3]);
}

// ---------------------------------------------------------------------------------------------
// "Its controller reveals", "a copy of it", "a duplicate of it"
// ---------------------------------------------------------------------------------------------

#[test]
fn indomitable_creativity_reveals_from_each_controllers_library() {
    let mut board = Board::new("Indomitable Creativity", &[(Red, 6)], CREATURES);
    let targets = board.opposing();
    // Each player's first two artifacts or creatures come after a land.
    let cards = ["Forest", "Sol Ring", "Forest", "Serra Angel", "Memnite"];
    let libraries = PLAYERS.map(|player| board.table.library(player, &cards));
    let mut runner = board.table.start();
    let mut answers = Answers {
        x: 3,
        ..Answers::targeting(&targets)
    };
    cast(&mut runner, board.spell, &mut answers);
    let entered = libraries.map(|cards| {
        cards
            .into_iter()
            .filter(|card| zone(&runner, *card) == Zone::Battlefield)
            .count()
    });
    assert_eq!(entered, [0, 2, 1]);
}

#[test]
fn red_suns_twilight_copies_each_artifact_once() {
    for (x, copies) in [(4, vec![]), (5, vec!["Mind Stone", "Sol Ring", "Sol Ring"])] {
        let board = Board::new("Red Sun's Twilight", &[(Red, 7)], ARTIFACTS);
        let targets = board.opposing();
        let mut runner = board.table.start();
        let mut answers = Answers {
            x,
            ..Answers::targeting(&targets)
        };
        cast(&mut runner, board.spell, &mut answers);
        assert!(targets
            .iter()
            .all(|id| zone(&runner, *id) == Zone::Graveyard));
        let [mut mine, first, second] = tokens(&runner);
        mine.sort_unstable();
        assert_eq!((mine, first, second), (copies, vec![], vec![]), "X = {x}");
    }
}

#[test]
fn replicating_terror_duplicates_each_sacrificed_creature() {
    let mut table = Table::new(3);
    let spell = table.hand(P0, "Replicating Terror");
    table.battlefield(P1, "Hill Giant");
    table.battlefield(P2, "Craw Wurm");
    table.mana(P0, &[(Black, 5)]);
    let mut runner = table.start();
    cast(&mut runner, spell, &mut Answers::default());
    let state = runner.state();
    let graveyard: BTreeSet<&str> = state.players[0]
        .graveyard
        .iter()
        .map(|id| state.objects[id].name.as_str())
        .collect();
    assert_eq!(
        graveyard,
        BTreeSet::from(["Craw Wurm", "Hill Giant", "Replicating Terror"])
    );
}

// ---------------------------------------------------------------------------------------------
// The same as a trigger, a chapter and a loyalty ability
// ---------------------------------------------------------------------------------------------

/// Plays on to the next first main phase of P0, with its trigger settled.
fn next_turn_of_p0(runner: &mut GameRunner, answers: &mut Answers) {
    loop {
        pass_until(runner, Phase::End, answers);
        pass_until(runner, Phase::Upkeep, answers);
        if runner.state().active_player == P0 {
            pass_until(runner, Phase::PreCombatMain, answers);
            settle(runner, answers);
            return;
        }
    }
}

#[test]
fn king_solomons_frogs_draw_for_each_controller() {
    let mut table = Table::new(3);
    let frogs = table.hand(P0, "King Solomon's Frogs");
    let targets = [
        table.battlefield(P1, "Hill Giant"),
        table.battlefield(P2, "Craw Wurm"),
    ];
    for player in PLAYERS {
        table.library(player, &["Shock"; 3]);
    }
    table.mana(P0, &[(White, 4)]);
    let mut runner = table.start();
    cast(&mut runner, frogs, &mut Answers::targeting(&targets));
    assert_eq!(targets.map(|id| zone(&runner, id)), [Zone::Exile; 2]);
    assert_eq!(each_player(&runner, hand), [0, 1, 1]);
}

#[test]
fn wills_last_ability_makes_an_elemental_for_each_controller() {
    let mut table = Table::new(3);
    let will = table.battlefield(P0, "Will, Scholar of Frost");
    table.scenario.with_counter(will, CounterType::Loyalty, 7);
    let targets = [
        table.battlefield(P1, "Hill Giant"),
        table.battlefield(P1, "Sol Ring"),
        table.battlefield(P2, "Craw Wurm"),
    ];
    let mut runner = table.start();
    activate(&mut runner, will, 2, &mut Answers::targeting(&targets));
    assert_eq!(targets.map(|id| zone(&runner, id)), [Zone::Exile; 3]);
    assert_eq!(
        tokens(&runner),
        [vec![], vec!["Elemental"; 2], vec!["Elemental"]]
    );
}

#[test]
fn the_phasing_of_zhalfirs_last_chapter_pays_each_controller() {
    // Its trigger's event names P0, which is not "its controller".
    let mut table = Table::new(3);
    let saga = table.battlefield(P0, "The Phasing of Zhalfir");
    table.scenario.with_counter(saga, CounterType::Lore, 2);
    for (player, name) in [(P0, CREATURES[0]), (P1, CREATURES[1]), (P1, CREATURES[2])] {
        table.battlefield(player, name);
    }
    table.battlefield(P2, CREATURES[3]);
    for player in PLAYERS {
        table.library(player, &["Shock"; 5]);
    }
    let mut runner = table.start();
    next_turn_of_p0(&mut runner, &mut Answers::default());
    assert_eq!(zone(&runner, saga), Zone::Graveyard);
    assert_eq!(
        tokens(&runner),
        [
            vec!["Phyrexian"],
            vec!["Phyrexian", "Phyrexian"],
            vec!["Phyrexian"]
        ]
    );
}

/// The whole card, for its warning.
#[test]
fn the_curse_of_fenric_tells_its_whole_story() {
    let mut table = Table::new(3);
    let saga = table.hand(P0, "The Curse of Fenric");
    let destroyed = [
        table.battlefield(P0, "Runeclaw Bear"),
        table.battlefield(P1, "Hill Giant"),
        table.battlefield(P2, "Craw Wurm"),
    ];
    let angel = table.battlefield(P1, "Serra Angel");
    let bystander = table.battlefield(P2, "Grizzly Bears");
    for player in PLAYERS {
        table.library(player, &["Shock"; 5]);
    }
    table.mana(P0, &[(Green, 2), (White, 2)]);
    let mut runner = table.start();
    // A real game knows all creature types from its card data.
    runner.state_mut().all_creature_types = ["Angel", "Horror"].map(String::from).to_vec();

    // I: up to one creature of each player, and a Mutant for its controller.
    cast(&mut runner, saga, &mut Answers::targeting(&destroyed));
    assert_eq!(destroyed.map(|id| zone(&runner, id)), [Zone::Graveyard; 3]);
    assert_eq!(
        tokens(&runner),
        [vec!["Mutant"], vec!["Mutant"], vec!["Mutant"]]
    );
    let mutants = PLAYERS.map(|player| {
        let state = runner.state();
        *state
            .battlefield
            .iter()
            .find(|id| state.objects[id].is_token && state.objects[id].controller == player)
            .expect("a Mutant")
    });
    for mutant in mutants {
        assert_eq!(power_toughness(&runner, mutant), (3, 3));
        assert!(runner.state().objects[&mutant].has_keyword(&Keyword::Deathtouch));
    }

    // II: a nontoken creature becomes Fenric and loses all abilities.
    let mut answers = Answers::targeting(&[angel]);
    next_turn_of_p0(&mut runner, &mut answers);
    let chosen = answers
        .asked
        .iter()
        .find(|asked| asked.prompt == "TriggerTargetSelection")
        .expect("the chapter asks for a target");
    assert_eq!(
        chosen.offered.iter().copied().collect::<BTreeSet<_>>(),
        BTreeSet::from([angel, bystander]),
        "nontoken creatures"
    );
    let fenric = &runner.state().objects[&angel];
    assert_eq!(fenric.name, "Fenric");
    assert_eq!(power_toughness(&runner, angel), (6, 6));
    assert!(!fenric.has_keyword(&Keyword::Flying) && !fenric.has_keyword(&Keyword::Vigilance));
    assert!(fenric.card_types.supertypes.contains(&Supertype::Legendary));
    assert_eq!(fenric.card_types.subtypes, ["Horror"]);

    // III: a Mutant fights Fenric. Deathtouch kills one, 6 damage the other.
    next_turn_of_p0(&mut runner, &mut Answers::targeting(&[mutants[0], angel]));
    assert_eq!(zone(&runner, angel), Zone::Graveyard);
    assert!(!runner.state().battlefield.contains(&mutants[0]));
    assert!(runner.state().battlefield.contains(&mutants[1]));
    assert_eq!(zone(&runner, saga), Zone::Graveyard);
}

// ---------------------------------------------------------------------------------------------
// What means one player or one object stays as it is
// ---------------------------------------------------------------------------------------------

#[test]
fn mogg_infestation_pays_the_target_player() {
    // "That player" is the target, whoever owns what died.
    let mut board = Board::new("Mogg Infestation", &[(Red, 5)], CREATURES);
    let mut runner = {
        let treason = board.table.hand(P0, "Act of Treason");
        board.table.mana(P0, &[(Red, 3)]);
        let mut runner = board.table.start();
        cast(
            &mut runner,
            treason,
            &mut Answers::targeting(&[board.permanents[1]]),
        );
        runner
    };
    let mut answers = Answers {
        targets: vec![TargetRef::Player(P0)],
        ..Default::default()
    };
    cast(&mut runner, board.spell, &mut answers);
    let died = [0, 1].map(|index| zone(&runner, board.permanents[index]));
    assert_eq!(died, [Zone::Graveyard; 2]);
    assert_eq!(tokens(&runner), [vec!["Goblin"; 4], vec![], vec![]]);
}

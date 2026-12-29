//! A bot that was given a plan for its deck, at the chooser that plays the games.
//!
//! Real cards on made-up boards. Every choice is taken with several seeds and has to be the
//! same with all of them.

// As in the crate itself: the proof that a `GameState` is `Send` exceeds the default of 128.
#![recursion_limit = "512"]

mod draft;
mod order;
mod prompts;

use std::sync::{Arc, OnceLock};

use engine::database::CardDatabase;
use engine::game::game_object::GameObject;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::game::scenario_db::GameScenarioDbExt;
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::{CastPaymentMode, GameRng, GameState, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaCostShard};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;
use phase_ai::config::{create_config_for_players, AiConfig, AiDifficulty, Platform};
use phase_ai::game_plan::{GamePlan, PlanRule, Until, Wanted};
use phase_ai::{choose_action_with_session, AiSession};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};

const SEEDS: u64 = 12;
const THIS_TURN: u32 = 9;

fn cards() -> &'static CardDatabase {
    static CARDS: OnceLock<CardDatabase> = OnceLock::new();
    CARDS.get_or_init(|| {
        CardDatabase::from_integration_fixture_cached().expect("the fixture can be read")
    })
}

/// A board in the bot's own first main phase.
struct Board {
    scenario: GameScenario,
}

impl Board {
    fn new() -> Self {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        // Enough for a few draws: the bot leaves five cards in its library.
        for player in [P0, P1] {
            for _ in 0..10 {
                scenario.add_real_card(player, "Plains", Zone::Library, cards());
            }
        }
        Self { scenario }
    }

    fn with(mut self, zone: Zone, names: &[&str]) -> Self {
        for name in names {
            self.add(zone, name);
        }
        self
    }

    fn with_lands(mut self, count: usize, name: &str) -> Self {
        for _ in 0..count {
            self.add(Zone::Battlefield, name);
        }
        self
    }

    fn add(&mut self, zone: Zone, name: &str) -> ObjectId {
        self.scenario.add_real_card(P0, name, zone, cards())
    }

    fn at(mut self, phase: Phase) -> Self {
        self.scenario.at_phase(phase);
        self
    }

    fn build(self) -> GameRunner {
        let mut game = self.scenario.build();
        let state = game.state_mut();
        // The turn of the board: nothing on it came into play in this turn.
        state.turn_number = THIS_TURN;
        state.players[0].turns_taken = 5;
        for id in state.battlefield.clone() {
            let object = state.objects.get_mut(&id).expect("a permanent");
            object.entered_battlefield_turn = Some(1);
            object.tapped = false;
        }
        game
    }
}

fn plan(rules: &[PlanRule]) -> GamePlan {
    GamePlan {
        rules: rules.to_vec(),
    }
}

fn early(card: &str) -> PlanRule {
    PlanRule::PlayEarly { card: card.into() }
}

fn save(card: &str, until: Until) -> PlanRule {
    PlanRule::SaveUntil {
        card: card.into(),
        until,
    }
}

fn each_turn(card: &str) -> PlanRule {
    PlanRule::UseEveryTurn { card: card.into() }
}

fn spare_mana(card: &str) -> PlanRule {
    PlanRule::SpareMana { card: card.into() }
}

fn find(wanted: &[Wanted]) -> PlanRule {
    PlanRule::FindFirst {
        wanted: wanted.to_vec(),
    }
}

fn card(name: &str) -> Wanted {
    Wanted::Card { name: name.into() }
}

fn new_cave() -> Wanted {
    Wanted::NewOfType {
        subtype: "Cave".into(),
    }
}

/// The seat that the solo games are played with.
fn config(players: usize, seed: u64) -> AiConfig {
    create_config_for_players(AiDifficulty::Easy, Platform::Native, players as u8)
        .into_measurement(seed)
        .winning_fast()
}

fn session(state: &GameState, plan: &GamePlan) -> Arc<AiSession> {
    AiSession::arc_from_game(state).with_game_plan(P0, plan.clone())
}

fn choice(state: &GameState, session: &Arc<AiSession>, seed: u64) -> GameAction {
    choose_action_with_session(
        state,
        P0,
        &config(state.players.len(), seed),
        &mut StdRng::seed_from_u64(seed),
        session,
    )
    .expect("the bot has a move")
}

/// What a bot with this plan does here, seed by seed.
fn choices(game: &GameRunner, plan: &GamePlan) -> Vec<GameAction> {
    let state = game.state();
    (0..SEEDS)
        .map(|seed| choice(state, &session(state, plan), seed))
        .collect()
}

/// What it does with every seed.
fn choose(game: &GameRunner, plan: &GamePlan) -> GameAction {
    let choices = choices(game, plan);
    assert!(
        choices.iter().all(|other| *other == choices[0]),
        "the choice depends on the seed: {choices:?}"
    );
    choices[0].clone()
}

/// Leaves so many cards in the library.
fn cut_library(game: &mut GameRunner, cards: usize) {
    let library = &mut game.state_mut().players[0].library;
    while library.len() > cards {
        library.pop_back();
    }
}

/// Puts cards of the library on its top, the first one uppermost.
fn put_on_top(state: &mut GameState, cards: &[ObjectId]) {
    let library = &mut state.players[0].library;
    library.retain(|id| !cards.contains(id));
    for id in cards.iter().rev() {
        library.push_front(*id);
    }
}

/// The name of the card that an action plays, casts, uses or takes.
fn acts_on(game: &GameRunner, action: &GameAction) -> Option<String> {
    let object = match action {
        GameAction::SelectCards { cards } => match cards.as_slice() {
            [card] => *card,
            _ => return None,
        },
        GameAction::ChooseTarget {
            target: Some(TargetRef::Object(target)),
        } => *target,
        action => action.source_object()?,
    };
    Some(game.state().objects[&object].name.clone())
}

fn chosen_card(game: &GameRunner, plan: &GamePlan) -> Option<String> {
    acts_on(game, &choose(game, plan))
}

fn casts(game: &GameRunner, plan: &GamePlan, name: &str) -> bool {
    let action = choose(game, plan);
    matches!(action, GameAction::CastSpell { .. })
        && acts_on(game, &action).as_deref() == Some(name)
}

fn uses(game: &GameRunner, plan: &GamePlan, name: &str) -> bool {
    let action = choose(game, plan);
    matches!(action, GameAction::ActivateAbility { .. })
        && acts_on(game, &action).as_deref() == Some(name)
}

fn in_hand(game: &GameRunner, name: &str) -> ObjectId {
    *game.state().players[0]
        .hand
        .iter()
        .find(|id| game.state().objects[id].name == name)
        .expect("the card is in hand")
}

fn cast(game: &mut GameRunner, name: &str) {
    let spell = in_hand(game, name);
    let card_id = game.state().objects[&spell].card_id;
    game.act(GameAction::CastSpell {
        object_id: spell,
        card_id,
        targets: vec![],
        payment_mode: CastPaymentMode::Auto,
    })
    .expect("it can be cast");
}

/// A game in which a tutor has just resolved, and the bot looks through its library.
fn searching(tutor: &str, land: &str, board: Board) -> GameRunner {
    let mut game = board.with_lands(6, land).with(Zone::Hand, &[tutor]).build();
    cast(&mut game, tutor);
    game.advance_until_stack_empty();
    assert!(
        matches!(game.state().waiting_for, WaitingFor::SearchChoice { .. }),
        "{:?}",
        game.state().waiting_for
    );
    game
}

// Find first.

#[test]
fn a_search_takes_the_wanted_land() {
    let game = searching(
        "Demonic Tutor",
        "Swamp",
        Board::new().with(
            Zone::Library,
            &["Thunderfoot Baloth", "Serra Angel", "Strip Mine"],
        ),
    );
    let wanted = plan(&[find(&[card("Strip Mine"), card("Serra Angel")])]);
    assert_eq!(chosen_card(&game, &wanted).as_deref(), Some("Strip Mine"));
    assert_ne!(
        chosen_card(&game, &GamePlan::default()).as_deref(),
        Some("Strip Mine"),
        "the bot wouldn't take it without the plan"
    );
}

#[test]
fn a_search_takes_the_next_wanted_card_when_the_first_is_there() {
    let wanted = plan(&[find(&[card("Strip Mine"), card("Squire")])]);
    for zone in [Zone::Battlefield, Zone::Hand] {
        let game = searching(
            "Demonic Tutor",
            "Swamp",
            Board::new().with(zone, &["Strip Mine"]).with(
                Zone::Library,
                &["Thunderfoot Baloth", "Squire", "Strip Mine"],
            ),
        );
        assert_eq!(
            chosen_card(&game, &wanted).as_deref(),
            Some("Squire"),
            "{zone:?}"
        );
    }
}

#[test]
fn a_search_that_cannot_take_the_first_wanted_card_takes_the_next_one() {
    let game = searching(
        "Worldly Tutor",
        "Forest",
        Board::new().with(
            Zone::Library,
            &["Strip Mine", "Thunderfoot Baloth", "Squire"],
        ),
    );
    let both = plan(&[find(&[card("Strip Mine"), card("Squire")])]);
    assert_eq!(chosen_card(&game, &both).as_deref(), Some("Squire"));

    // Nothing that is wanted can be taken: the bot's usual choice.
    let land = plan(&[find(&[card("Strip Mine")])]);
    assert_eq!(choose(&game, &land), choose(&game, &GamePlan::default()));
}

#[test]
fn a_search_takes_a_cave_with_a_name_that_is_not_there_yet() {
    let game = searching(
        "Demonic Tutor",
        "Swamp",
        Board::new()
            .with(Zone::Battlefield, &["Sunken Palace"])
            .with(Zone::Hand, &["Captivating Cave"])
            .with(
                Zone::Library,
                &[
                    "Sunken Palace",
                    "Captivating Cave",
                    "Thunderfoot Baloth",
                    "Hidden Nursery",
                ],
            ),
    );
    let caves = plan(&[find(&[new_cave()])]);
    assert_eq!(
        chosen_card(&game, &caves).as_deref(),
        Some("Hidden Nursery")
    );
}

/// Of a search for several cards only the selections of its first cards are issued.
#[test]
fn a_search_for_two_cards_takes_both_wanted_ones_wherever_they_are() {
    for wanted_first in [true, false] {
        let wanted = ["Hidden Nursery", "Strip Mine"];
        let others = ["Island"; 20];
        let library = if wanted_first {
            [&wanted[..], &others[..]].concat()
        } else {
            [&others[..], &wanted[..]].concat()
        };
        let game = searching(
            "Final Parting",
            "Swamp",
            Board::new().with(Zone::Library, &library),
        );
        let rules = plan(&[find(&[card("Strip Mine"), new_cave()])]);
        let GameAction::SelectCards { cards } = choose(&game, &rules) else {
            panic!("a search is answered with cards");
        };
        let mut names: Vec<&str> = cards
            .iter()
            .map(|id| game.state().objects[id].name.as_str())
            .collect();
        names.sort_unstable();
        assert_eq!(names, ["Hidden Nursery", "Strip Mine"]);
    }
}

#[test]
fn a_look_at_the_top_cards_takes_the_wanted_one() {
    let mut board = Board::new()
        .with_lands(4, "Island")
        .with(Zone::Hand, &["Impulse"]);
    let top: Vec<ObjectId> = ["Thunderfoot Baloth", "Serra Angel", "Squire", "Strip Mine"]
        .iter()
        .map(|name| board.add(Zone::Library, name))
        .collect();
    let mut game = board.build();
    put_on_top(game.state_mut(), &top);
    cast(&mut game, "Impulse");
    game.advance_until_stack_empty();
    assert!(
        matches!(game.state().waiting_for, WaitingFor::DigChoice { .. }),
        "{:?}",
        game.state().waiting_for
    );
    let wanted = plan(&[find(&[card("Strip Mine")])]);
    assert_eq!(chosen_card(&game, &wanted).as_deref(), Some("Strip Mine"));
    assert_eq!(
        chosen_card(&game, &GamePlan::default()).as_deref(),
        Some("Thunderfoot Baloth")
    );
}

#[test]
fn a_wanted_card_comes_back_from_the_graveyard() {
    let mut game = Board::new()
        .with_lands(4, "Forest")
        .with(Zone::Hand, &["Regrowth"])
        .with(
            Zone::Graveyard,
            &["Thunderfoot Baloth", "Strip Mine", "Squire"],
        )
        .build();
    cast(&mut game, "Regrowth");
    assert!(
        matches!(game.state().waiting_for, WaitingFor::TargetSelection { .. }),
        "{:?}",
        game.state().waiting_for
    );
    let wanted = plan(&[find(&[card("Squire"), card("Strip Mine")])]);
    assert_eq!(chosen_card(&game, &wanted).as_deref(), Some("Squire"));
}

#[test]
fn a_wanted_land_is_the_land_of_the_turn() {
    let game = Board::new()
        .with(Zone::Hand, &["Forest", "Hidden Nursery", "Strip Mine"])
        .with(Zone::Battlefield, &["Forest"])
        .build();
    let wanted = plan(&[find(&[card("Strip Mine"), new_cave()])]);
    assert_eq!(chosen_card(&game, &wanted).as_deref(), Some("Strip Mine"));
    let caves = plan(&[find(&[new_cave()])]);
    assert_eq!(
        chosen_card(&game, &caves).as_deref(),
        Some("Hidden Nursery")
    );
}

/// The card is wanted for its front, a spell; its back is a land.
#[test]
fn a_wanted_spell_with_a_land_on_its_back_is_not_the_land_of_the_turn() {
    let game = Board::new()
        .with_lands(1, "Mountain")
        .with(Zone::Hand, &["Shatterskull Smashing", "Mountain"])
        .build();
    let wanted = plan(&[find(&[card("Shatterskull Smashing")])]);
    assert_eq!(
        choices(&game, &wanted),
        choices(&game, &GamePlan::default())
    );
}

// Play early.

#[test]
fn an_early_card_is_cast_before_a_dearer_one() {
    let game = Board::new()
        .with_lands(5, "Plains")
        .with(Zone::Hand, &["Serra Angel", "Squire"])
        .build();
    assert!(casts(&game, &plan(&[early("Squire")]), "Squire"));
    assert!(casts(&game, &plan(&[early("Serra Angel")]), "Serra Angel"));
}

#[test]
fn the_land_comes_before_an_early_card() {
    let game = Board::new()
        .with_lands(4, "Plains")
        .with(Zone::Hand, &["Serra Angel", "Squire", "Plains", "Forest"])
        .build();
    for action in choices(&game, &plan(&[early("Squire")])) {
        assert!(matches!(action, GameAction::PlayLand { .. }), "{action:?}");
    }
}

#[test]
fn of_two_early_cards_the_one_higher_in_the_list_comes_first() {
    let game = Board::new()
        .with_lands(5, "Plains")
        .with(Zone::Hand, &["Serra Angel", "Eager Cadet", "Squire"])
        .build();
    for (first, second) in [("Squire", "Eager Cadet"), ("Eager Cadet", "Squire")] {
        assert!(casts(&game, &plan(&[early(first), early(second)]), first));
    }
}

#[test]
fn the_commander_can_be_the_early_card() {
    let mut board = Board::new()
        .with_lands(5, "Plains")
        .with(Zone::Hand, &["Serra Angel", "Squire"]);
    let commander = board.add(Zone::Command, "Isamaru, Hound of Konda");
    board.scenario.with_commander(commander);
    let mut game = board.build();
    game.state_mut().format_config = engine::types::format::FormatConfig::commander();
    assert!(casts(
        &game,
        &plan(&[early("Isamaru, Hound of Konda")]),
        "Isamaru, Hound of Konda"
    ));
}

// Save until.

/// Five Forests and Overwhelming Stampede in hand ("creatures you control get +X/+X, where X
/// is the greatest power among them"), next to `angels` with 4 power that can attack.
fn stampede(angels: usize) -> Board {
    Board::new()
        .with_lands(5, "Forest")
        .with(Zone::Hand, &["Overwhelming Stampede"])
        .with(Zone::Battlefield, &vec!["Serra Angel"; angels])
}

const STAMPEDE: &str = "Overwhelming Stampede";

fn stampede_plan() -> GamePlan {
    plan(&[save(STAMPEDE, Until::ItWins)])
}

/// The opponent's life as in Commander.
fn at_forty(board: Board) -> GameRunner {
    let mut game = board.build();
    game.state_mut().players[1].life = 40;
    game
}

#[test]
fn a_card_that_wins_is_kept_until_it_does() {
    // One Angel hits for 8, five hit for 40.
    let early = at_forty(stampede(1));
    assert!(casts(&early, &GamePlan::default(), STAMPEDE));
    assert_eq!(
        choose(&early, &stampede_plan()),
        GameAction::PassPriority,
        "the pass is always left"
    );
    assert!(!casts(&at_forty(stampede(4)), &stampede_plan(), STAMPEDE));
    assert!(casts(&at_forty(stampede(5)), &stampede_plan(), STAMPEDE));
}

#[test]
fn the_land_of_the_turn_is_played_while_a_card_waits() {
    let game = at_forty(stampede(1).with(Zone::Hand, &["Forest"]));
    let action = choose(&game, &stampede_plan());
    assert!(matches!(action, GameAction::PlayLand { .. }), "{action:?}");
}

#[test]
fn a_card_that_wins_by_attacking_waits_for_the_attack() {
    let after_combat = at_forty(stampede(5).at(Phase::PostCombatMain));
    assert!(!casts(&after_combat, &stampede_plan(), STAMPEDE));

    let mut blocked = stampede(5);
    blocked
        .scenario
        .add_real_card(P1, "Squire", Zone::Battlefield, cards());
    assert!(!casts(&at_forty(blocked), &stampede_plan(), STAMPEDE));
}

#[test]
fn only_creatures_that_can_attack_count_for_a_win() {
    for hinder in [
        |angel: &mut GameObject| angel.tapped = true,
        |angel: &mut GameObject| angel.entered_battlefield_turn = Some(THIS_TURN),
    ] {
        let mut game = at_forty(stampede(5));
        let state = game.state_mut();
        let angel = *state
            .battlefield
            .iter()
            .find(|id| state.objects[id].name == "Serra Angel")
            .expect("an Angel");
        hinder(state.objects.get_mut(&angel).expect("the Angel"));
        assert!(!casts(&game, &stampede_plan(), STAMPEDE));
    }
}

#[test]
fn a_creature_that_comes_with_a_bonus_for_all_can_win() {
    const CAPTAIN: &str = "Captain of the Last Charge";
    let until_it_wins = plan(&[save(CAPTAIN, Until::ItWins)]);
    // It can't attack itself; the Angels hit for 8 each.
    for (angels, wins) in [(4, false), (5, true)] {
        let mut board = Board::new()
            .with_lands(4, "Plains")
            .with(Zone::Battlefield, &vec!["Serra Angel"; angels]);
        board
            .scenario
            .add_creature_to_hand_from_oracle(
                P0,
                CAPTAIN,
                3,
                3,
                "When this creature enters, creatures you control get +4/+4 until end of turn.",
            )
            .with_mana_cost(ManaCost::generic(4));
        assert_eq!(
            casts(&at_forty(board), &until_it_wins, CAPTAIN),
            wins,
            "{angels} Angels"
        );
    }
}

/// Its back is a land, and playing that wins nothing.
#[test]
fn a_spell_with_a_land_on_its_back_is_asked_for_itself() {
    let mut game = Board::new()
        .with_lands(2, "Plains")
        .with(Zone::Battlefield, &["Serra Angel"])
        .with(Zone::Hand, &["Legion Leadership"])
        .build();
    // "Double target creature's power."
    game.state_mut().players[1].life = 8;
    let leadership = plan(&[save("Legion Leadership", Until::ItWins)]);
    assert!(casts(&game, &leadership, "Legion Leadership"));
}

#[test]
fn one_opponent_without_a_blocker_is_enough_for_a_win() {
    for (blockers, wins) in [
        (&[P1][..], true),
        (&[PlayerId(2)][..], true),
        (&[P1, PlayerId(2)][..], false),
    ] {
        let mut board = Board {
            scenario: GameScenario::new_n_player(3, 7),
        }
        .at(Phase::PreCombatMain)
        .with_lands(5, "Forest")
        .with(Zone::Hand, &[STAMPEDE])
        .with(Zone::Battlefield, &["Serra Angel"; 5]);
        for blocker in blockers {
            board
                .scenario
                .add_real_card(*blocker, "Squire", Zone::Battlefield, cards());
        }
        let mut game = board.build();
        for opponent in &mut game.state_mut().players[1..] {
            opponent.life = 40;
        }
        assert_eq!(
            casts(&game, &stampede_plan(), STAMPEDE),
            wins,
            "blockers of {blockers:?}"
        );
    }
}

/// "Reveal cards from the top of your library until you reveal a nonland card. Erratic
/// Explosion deals damage equal to that card's mana value."
#[test]
fn the_order_of_the_library_does_not_tell_whether_a_card_wins() {
    let on_top = |top: &str| {
        let mut board = Board::new()
            .with_lands(3, "Mountain")
            .with(Zone::Hand, &["Erratic Explosion"]);
        let deck: Vec<ObjectId> = ["Squire", "Squire", "Squire", "Thunderfoot Baloth"]
            .iter()
            .map(|name| board.add(Zone::Library, name))
            .collect();
        let mut game = board.build();
        let state = game.state_mut();
        state.players[1].life = 6;
        let first = *deck
            .iter()
            .find(|id| state.objects[id].name == top)
            .expect("the card is there");
        put_on_top(state, &[first]);
        choices(&game, &plan(&[save("Erratic Explosion", Until::ItWins)]))
    };
    assert_eq!(on_top("Thunderfoot Baloth"), on_top("Squire"));
}

#[test]
fn the_dice_to_come_do_not_tell_whether_a_card_wins() {
    const SHOT: &str = "Lucky Shot";
    let mut board = Board::new().with_lands(2, "Mountain");
    board
        .scenario
        .add_spell_to_hand_from_oracle(
            P0,
            SHOT,
            false,
            "Flip a coin. If you win the flip, this spell deals 20 damage to target opponent.",
        )
        .with_mana_cost(ManaCost::generic(2));
    let mut game = board.build();
    let until_it_wins = plan(&[save(SHOT, Until::ItWins)]);
    let answers: Vec<GameAction> = (0..8)
        .map(|dice| {
            game.state_mut().rng = GameRng::seed_from_u64(dice);
            choice(game.state(), &session(game.state(), &until_it_wins), 1)
        })
        .collect();
    assert!(
        answers.iter().all(|answer| *answer == answers[0]),
        "{answers:?}"
    );
}

/// A card that wins now and then isn't played as soon as one trial of it wins.
#[test]
fn a_card_that_wins_every_other_time_does_not_count_as_winning() {
    const SHOT: &str = "Lucky Shot";
    let mut board = Board::new().with_lands(2, "Mountain");
    board
        .scenario
        .add_spell_to_hand_from_oracle(
            P0,
            SHOT,
            false,
            "Flip a coin. If you win the flip, this spell deals 20 damage to target opponent.",
        )
        .with_mana_cost(ManaCost::generic(2));
    let mut game = board.build();
    let until_it_wins = plan(&[save(SHOT, Until::ItWins)]);
    // In each position the trials fall otherwise.
    let positions = 40;
    let cast = (0..positions)
        .filter(|position| {
            game.state_mut().players[0].life = 20 + position;
            let action = choice(game.state(), &session(game.state(), &until_it_wins), 1);
            acts_on(&game, &action).as_deref() == Some(SHOT)
        })
        .count();
    assert!(cast * 4 < positions as usize, "{cast} of {positions}");
}

/// The bot keeps some cards in its library, but not when the game ends with this draw.
#[test]
fn a_draw_that_wins_may_empty_the_library() {
    const FLOOD: &str = "Flood of Thought";
    let with_the_opponent_at = |life, text: &str, cost| {
        let mut board = Board::new().with_lands(6, "Island");
        board.scenario.add_enchantment_from_oracle(
            P0,
            "Biting Whispers",
            "Whenever you draw a card, each opponent loses 1 life.",
        );
        board
            .scenario
            .add_spell_to_hand_from_oracle(P0, FLOOD, false, text)
            .with_mana_cost(cost);
        let mut game = board.build();
        cut_library(&mut game, 5);
        game.state_mut().players[1].life = life;
        game
    };
    let until_it_wins = plan(&[save(FLOOD, Until::ItWins)]);
    let four = |life| with_the_opponent_at(life, "Draw four cards.", ManaCost::generic(2));
    assert!(!casts(&four(4), &plan(&[early(FLOOD)]), FLOOD));
    assert!(!casts(&four(5), &until_it_wins, FLOOD));
    assert!(casts(&four(4), &until_it_wins, FLOOD));

    let x = ManaCost::Cost {
        shards: vec![ManaCostShard::X, ManaCostShard::Blue],
        generic: 0,
    };
    let mut game = with_the_opponent_at(5, "Draw X cards.", x);
    let action = choose(&game, &until_it_wins);
    let session = session(game.state(), &until_it_wins);
    assert_eq!(acts_on(&game, &action).as_deref(), Some(FLOOD));
    // The session remembers what the card is cast for.
    assert_eq!(choice(game.state(), &session, 1), action);
    game.act(action).expect("it can be cast");
    assert_eq!(
        choice(game.state(), &session, 1),
        GameAction::ChooseX { value: 5 }
    );
}

/// The habits keep a spell that only takes something from opponents who have nothing. Not
/// when the plan has found that it wins.
#[test]
fn a_spell_that_finds_nothing_to_harm_is_cast_if_it_wins() {
    const STORM: &str = "Storm over the Plains";
    let with_the_opponent_at = |life| {
        let mut board = Board::new().with_lands(4, "Plains");
        board.scenario.add_enchantment_from_oracle(
            P0,
            "Hollow Chorus",
            "Whenever you cast a sorcery spell, each opponent loses 3 life.",
        );
        board
            .scenario
            .add_spell_to_hand_from_oracle(
                P0,
                STORM,
                false,
                "Destroy all creatures your opponents control.",
            )
            .with_mana_cost(ManaCost::generic(4));
        let mut game = board.build();
        game.state_mut().players[1].life = life;
        game
    };
    let until_it_wins = plan(&[save(STORM, Until::ItWins)]);
    assert!(!casts(
        &with_the_opponent_at(3),
        &GamePlan::default(),
        STORM
    ));
    assert!(!casts(&with_the_opponent_at(4), &until_it_wins, STORM));
    assert!(casts(&with_the_opponent_at(3), &until_it_wins, STORM));
}

/// The moment has come, but it isn't the last one.
#[test]
fn a_card_with_a_great_enough_x_leaves_some_of_the_library() {
    const FLOOD: &str = "Flood of Thought";
    let mut board = Board::new().with_lands(9, "Island");
    board
        .scenario
        .add_spell_to_hand_from_oracle(P0, FLOOD, false, "Draw X cards.")
        .with_mana_cost(ManaCost::Cost {
            shards: vec![ManaCostShard::X, ManaCostShard::Blue],
            generic: 0,
        });
    let mut game = board.build();
    cut_library(&mut game, 9);
    let from_three = plan(&[save(FLOOD, Until::XIsAtLeast { x: 3 })]);
    let action = choose(&game, &from_three);
    assert_eq!(acts_on(&game, &action).as_deref(), Some(FLOOD));
    game.act(action).expect("it can be cast");
    // It could be eight, but there are only nine cards.
    assert_eq!(choose(&game, &from_three), GameAction::ChooseX { value: 4 });
}

#[test]
fn a_spell_that_takes_the_last_life_wins() {
    // X is 7 with eight lands.
    for (life, wins) in [(7, true), (8, false)] {
        let mut game = Board::new()
            .with_lands(8, "Mountain")
            .with(Zone::Hand, &["Blaze"])
            .build();
        game.state_mut().players[1].life = life;
        let blaze = plan(&[save("Blaze", Until::ItWins)]);
        assert_eq!(casts(&game, &blaze, "Blaze"), wins, "at {life} life");
    }
}

/// The bot's choice in its own turn of that number, with the memory of the turns before.
fn choice_in_turn(game: &mut GameRunner, session: &Arc<AiSession>, turn: u32) -> GameAction {
    let state = game.state_mut();
    state.players[0].turns_taken = turn;
    state.turn_number = 2 * turn;
    choice(game.state(), session, 1)
}

#[test]
fn a_card_saved_in_vain_is_cast_in_the_third_turn_without_anything_else_to_do() {
    let mut game = at_forty(stampede(1));
    let session = session(game.state(), &stampede_plan());
    for turn in [6, 7] {
        for _ in 0..3 {
            assert_eq!(
                choice_in_turn(&mut game, &session, turn),
                GameAction::PassPriority,
                "turn {turn}"
            );
        }
    }
    let action = choice_in_turn(&mut game, &session, 8);
    assert_eq!(acts_on(&game, &action).as_deref(), Some(STAMPEDE));
}

/// The ability would take any amount of mana.
#[test]
fn a_card_saved_in_vain_does_not_wait_for_the_spare_mana_as_well() {
    let rules = plan(&[save(STAMPEDE, Until::ItWins), spare_mana(WELL)]);
    let mut game = at_forty(stampede(1).with_the_well());
    let session = session(game.state(), &rules);
    for turn in [6, 7] {
        let action = choice_in_turn(&mut game, &session, turn);
        assert_eq!(action, GameAction::PassPriority, "turn {turn}");
    }
    let action = choice_in_turn(&mut game, &session, 8);
    assert_eq!(acts_on(&game, &action).as_deref(), Some(STAMPEDE));
}

/// Also when the bot has cast the other card and only the saved one is left.
#[test]
fn a_turn_with_something_else_to_do_is_no_turn_of_waiting() {
    let hand =
        |others: &[&str]| at_forty(stampede(1).with_lands(2, "Forest").with(Zone::Hand, others));
    let mut idle = hand(&[]);
    let session = session(idle.state(), &stampede_plan());
    let turn_with_a_bear = |turn| {
        let mut busy = hand(&["Grizzly Bears"]);
        let action = choice_in_turn(&mut busy, &session, turn);
        assert_eq!(acts_on(&busy, &action).as_deref(), Some("Grizzly Bears"));
        busy.act(action).expect("it can be cast");
        busy.advance_until_stack_empty();
        choice(busy.state(), &session, 1)
    };
    for turn in 6..12 {
        assert_eq!(turn_with_a_bear(turn), GameAction::PassPriority, "{turn}");
    }
    // In turn 13 the bear only comes after the first look, so that turn doesn't count either.
    for turn in [12, 13] {
        let action = choice_in_turn(&mut idle, &session, turn);
        assert_eq!(action, GameAction::PassPriority, "turn {turn}");
    }
    assert_eq!(turn_with_a_bear(13), GameAction::PassPriority);
    let action = choice_in_turn(&mut idle, &session, 14);
    assert_eq!(action, GameAction::PassPriority);
    let action = choice_in_turn(&mut idle, &session, 15);
    assert_eq!(acts_on(&idle, &action).as_deref(), Some(STAMPEDE));
}

#[test]
fn a_turn_that_is_still_to_come_is_not_waited_for_in_vain() {
    let mut game = at_forty(stampede(1));
    let until = plan(&[save(STAMPEDE, Until::Turn { turn: 12 })]);
    let session = session(game.state(), &until);
    for turn in 6..12 {
        assert_eq!(
            choice_in_turn(&mut game, &session, turn),
            GameAction::PassPriority,
            "turn {turn}"
        );
    }
    let action = choice_in_turn(&mut game, &session, 12);
    assert_eq!(acts_on(&game, &action).as_deref(), Some(STAMPEDE));
}

#[test]
fn a_card_waits_for_enough_creatures() {
    let until = plan(&[save(STAMPEDE, Until::Creatures { count: 3 })]);
    assert!(!casts(&at_forty(stampede(2)), &until, STAMPEDE));
    assert!(casts(&at_forty(stampede(3)), &until, STAMPEDE));
}

#[test]
fn an_x_spell_waits_for_its_number_and_then_reaches_it() {
    let until = plan(&[save("Blaze", Until::XIsAtLeast { x: 7 })]);
    let hand = |lands| {
        Board::new()
            .with_lands(lands, "Mountain")
            .with(Zone::Hand, &["Blaze"])
    };
    assert!(!casts(&hand(7).build(), &until, "Blaze"));
    let mut game = hand(9).build();
    assert!(casts(&game, &until, "Blaze"));
    cast(&mut game, "Blaze");
    while !matches!(game.state().waiting_for, WaitingFor::ChooseXValue { .. }) {
        let action = choose(&game, &until);
        game.act(action).expect("the bot's own answer");
    }
    assert_eq!(
        choose(&game, &until),
        GameAction::ChooseX { value: 8 },
        "all there is"
    );
}

/// The bot sacrifices no creature for mana when it chooses X, so that mana doesn't count.
#[test]
fn an_x_spell_waits_for_mana_that_the_bot_will_really_use() {
    let until = plan(&[save("Blaze", Until::XIsAtLeast { x: 5 })]);
    let mut board = Board::new()
        .with_lands(4, "Mountain")
        .with(Zone::Hand, &["Blaze"])
        .with(Zone::Battlefield, &["Squire", "Squire"]);
    board
        .scenario
        .add_artifact_from_oracle(P0, "Old Altar", "Sacrifice a creature: Add {R}{R}.");
    assert!(!casts(&board.build(), &until, "Blaze"));
}

#[test]
fn a_saved_card_is_the_last_to_be_thrown_away() {
    let mut game = Board::new()
        .with_lands(2, "Forest")
        .with(
            Zone::Hand,
            &["Squire", "Serra Angel", "Serra Angel", "Serra Angel"],
        )
        .build();
    let hand: Vec<ObjectId> = game.state().players[0].hand.iter().copied().collect();
    game.state_mut().waiting_for = WaitingFor::DiscardToHandSize {
        player: P0,
        count: 1,
        cards: hand,
    };
    assert_eq!(
        chosen_card(&game, &GamePlan::default()).as_deref(),
        Some("Squire")
    );
    let saved = plan(&[save("Squire", Until::Turn { turn: 9 })]);
    assert_eq!(chosen_card(&game, &saved).as_deref(), Some("Serra Angel"));
}

// Abilities, of made-up cards.

const HALL: &str = "Hall of Return";
const WELL: &str = "Bottomless Well";
const LEDGER: &str = "Ledger of Debts";

impl Board {
    fn with_the_hall(mut self) -> Self {
        self.scenario.add_land_from_oracle(
            P0,
            HALL,
            "{T}: Add {C}.\n{2}, {T}, Return this land to its owner's hand: Draw a card.",
        );
        self
    }

    fn with_the_well(mut self) -> Self {
        self.scenario.add_artifact_from_oracle(
            P0,
            WELL,
            "{X}: Put X charge counters on this artifact.",
        );
        self
    }

    fn with_the_ledger(mut self) -> Self {
        self.scenario.add_artifact_from_oracle(
            P0,
            LEDGER,
            "{T}: Put a debt counter on this artifact. Draw a card.\n\
             At the beginning of your upkeep, you lose 1 life for each debt counter on this artifact.",
        );
        self
    }
}

#[test]
fn an_ability_is_paid_before_a_spell_and_before_the_land() {
    let game = Board::new()
        .with_lands(5, "Plains")
        .with_the_hall()
        .with(Zone::Hand, &["Serra Angel", "Plains"])
        .build();
    assert!(uses(&game, &plan(&[each_turn(HALL)]), HALL));
    // Higher in the list: the land, and then the card.
    let action = choose(&game, &plan(&[early("Serra Angel"), each_turn(HALL)]));
    assert!(matches!(action, GameAction::PlayLand { .. }), "{action:?}");
}

/// Four Islands next to the well, and these cards in hand.
fn well(hand: &[&str]) -> Board {
    Board::new()
        .with_lands(4, "Island")
        .with_the_well()
        .with(Zone::Hand, hand)
}

/// The same after combat, when what is left of the mana has no other use.
fn well_after_combat(hand: &[&str]) -> Board {
    well(hand).at(Phase::PostCombatMain)
}

#[test]
fn an_ability_is_used_once_each_turn() {
    let every_turn = plan(&[each_turn(WELL)]);
    let mut game = well(&["Merfolk Looter"]).build();
    assert!(uses(&game, &every_turn, WELL));
    let action = choose(&game, &every_turn);
    game.act(action).expect("it can be used");
    game.act(GameAction::ChooseX { value: 1 })
        .expect("one of four lands");
    game.advance_until_stack_empty();
    assert!(casts(&game, &every_turn, "Merfolk Looter"));
}

#[test]
fn spare_mana_goes_in_after_the_last_spell() {
    let spare = plan(&[spare_mana(WELL)]);
    let waiting = well_after_combat(&["Merfolk Looter"]).build();
    assert!(casts(&waiting, &spare, "Merfolk Looter"));
    // Too dear for four lands.
    let mut game = well_after_combat(&["Thunderfoot Baloth"]).build();
    assert!(uses(&game, &spare, WELL));
    let action = choose(&game, &spare);
    game.act(action).expect("it can be used");
    assert_eq!(choose(&game, &spare), GameAction::ChooseX { value: 4 });
}

/// Creatures that make mana attack first, and combat can bring a card.
#[test]
fn spare_mana_waits_until_after_combat() {
    let spare = plan(&[spare_mana(WELL)]);
    assert!(!uses(&well(&[]).build(), &spare, WELL));
    assert!(uses(&well_after_combat(&[]).build(), &spare, WELL));
}

/// After combat it would be wasted, and before that the bot sees to it itself.
#[test]
fn spare_mana_does_not_go_into_a_bonus_until_end_of_turn() {
    const GRINDER: &str = "Blade Grinder";
    let at = |phase| {
        let mut board = Board::new().with_lands(3, "Mountain").at(phase);
        board.scenario.add_creature_from_oracle(
            P0,
            GRINDER,
            2,
            2,
            "{1}: This creature gets +1/+0 until end of turn.",
        );
        board.build()
    };
    let spare = plan(&[spare_mana(GRINDER)]);
    let before = at(Phase::PreCombatMain);
    assert_eq!(
        choices(&before, &spare),
        choices(&before, &GamePlan::default())
    );
    let after = at(Phase::PostCombatMain);
    assert_eq!(choose(&after, &spare), GameAction::PassPriority);
}

/// Mana that stays in the pool isn't spare. Which lands pay is the engine's choice; of lands
/// that are alike it takes the first ones, here the Islands.
#[test]
fn spare_mana_is_what_would_go_away() {
    const JAR: &str = "Jar of Sunlight";
    let spare = plan(&[spare_mana(WELL)]);
    let with_lands = |islands, forests| {
        let mut board = Board::new()
            .with_lands(islands, "Island")
            .with_lands(forests, "Forest")
            .with_the_well()
            .at(Phase::PostCombatMain);
        board.scenario.add_enchantment_from_oracle(
            P0,
            JAR,
            "Players don't lose unspent green mana as steps and phases end.",
        );
        board.build()
    };
    assert_eq!(choose(&with_lands(0, 4), &spare), GameAction::PassPriority);
    let mut game = with_lands(2, 4);
    assert!(uses(&game, &spare, WELL));
    let action = choose(&game, &spare);
    game.act(action).expect("it can be used");
    assert_eq!(choose(&game, &spare), GameAction::ChooseX { value: 2 });
}

/// Without a plan nothing takes X while a creature grows with the mana that stays. A plan for
/// the ability goes before that, and what stays still isn't spare.
#[test]
fn a_plan_for_an_ability_goes_before_the_mana_that_a_creature_grows_with() {
    let at = |phase, islands, mountains| {
        let mut board = Board::new()
            .with_lands(islands, "Island")
            .with_lands(mountains, "Mountain")
            .with_the_well()
            .at(phase);
        board.scenario.add_creature_from_oracle(
            P0,
            "Made-up Hoarder",
            1,
            1,
            "Players don't lose unspent red mana as steps and phases end.\n\
             Made-up Hoarder gets +1/+1 for each unspent red mana you have.",
        );
        board.build()
    };
    let (before, after) = (Phase::PreCombatMain, Phase::PostCombatMain);
    let spare = plan(&[spare_mana(WELL)]);
    assert!(!uses(&at(after, 2, 4), &GamePlan::default(), WELL));
    assert!(uses(&at(after, 2, 4), &spare, WELL));
    assert!(!uses(&at(after, 0, 4), &spare, WELL));
    assert!(uses(&at(before, 0, 4), &plan(&[each_turn(WELL)]), WELL));
}

#[test]
fn a_card_that_is_saved_does_not_keep_the_spare_mana() {
    let spare = plan(&[
        spare_mana(WELL),
        save("Merfolk Looter", Until::Turn { turn: 20 }),
    ]);
    let game = well_after_combat(&["Merfolk Looter"]).build();
    assert!(uses(&game, &spare, WELL));
}

#[test]
fn an_ability_that_costs_life_stops_in_time() {
    let at_life = |life| {
        let mut game = Board::new()
            .with_lands(2, "Plains")
            .with_the_ledger()
            .build();
        game.state_mut().players[0].life = life;
        game
    };
    let stop = PlanRule::StopAtLife {
        card: LEDGER.into(),
        life: 10,
    };
    let careful = plan(&[stop.clone(), each_turn(LEDGER)]);
    assert!(uses(&at_life(11), &careful, LEDGER));
    assert!(!uses(&at_life(10), &careful, LEDGER));
    assert!(!uses(&at_life(10), &plan(&[stop]), LEDGER));
}

/// Without a rule the bot decides by itself how much life a card may cost. With one the
/// player's number counts, whether it is lower or higher.
#[test]
fn the_life_at_which_to_stop_is_the_players_choice() {
    const DEBT: &str = "Debt Machine";
    let uses_it = |debt, life, rules: &GamePlan| {
        let mut board = Board::new().with_lands(1, "Plains");
        let machine = board
            .scenario
            .add_artifact_from_oracle(
                P0,
                DEBT,
                "At the beginning of your upkeep, you lose 1 life for each debt counter on \
                 this artifact.\n{T}: Put a debt counter on this artifact, then draw a card.",
            )
            .id();
        let debt_counter = CounterType::Generic("debt".to_string());
        board.scenario.with_counter(machine, debt_counter, debt);
        let mut game = board.build();
        game.state_mut().players[0].life = life;
        uses(&game, rules, DEBT)
    };
    let alone = GamePlan::default();
    let until = |life| {
        plan(&[PlanRule::StopAtLife {
            card: DEBT.into(),
            life,
        }])
    };
    assert!(!uses_it(5, 25, &alone));
    assert!(uses_it(5, 25, &until(10)));
    assert!(!uses_it(5, 10, &until(10)));
    assert!(uses_it(1, 30, &alone));
    assert!(!uses_it(1, 30, &until(30)));
}

// The plan as a whole.

#[test]
fn of_two_rules_that_contradict_each_other_the_first_holds() {
    let game = Board::new()
        .with_lands(2, "Plains")
        .with(Zone::Hand, &["Squire"])
        .build();
    let (now, later) = (early("Squire"), save("Squire", Until::Turn { turn: 20 }));
    assert!(casts(&game, &plan(&[now.clone(), later.clone()]), "Squire"));
    assert!(!casts(&game, &plan(&[later, now]), "Squire"));
}

#[test]
fn the_plan_does_not_make_the_bot_harm_itself() {
    // The only creature is its own.
    let game = Board::new()
        .with_lands(3, "Swamp")
        .with(Zone::Battlefield, &["Serra Angel"])
        .with(Zone::Hand, &["Murder"])
        .build();
    assert!(!casts(&game, &plan(&[early("Murder")]), "Murder"));
}

#[test]
fn a_plan_about_cards_that_are_not_there_changes_nothing() {
    let game = Board::new()
        .with_lands(5, "Plains")
        .with(Zone::Hand, &["Serra Angel", "Squire", "Plains", "Forest"])
        .build();
    let elsewhere = plan(&[
        find(&[card("Strip Mine"), new_cave()]),
        early("Grizzly Bears"),
        save(STAMPEDE, Until::ItWins),
        each_turn(HALL),
        spare_mana(WELL),
    ]);
    assert_eq!(
        choices(&game, &elsewhere),
        choices(&game, &GamePlan::default())
    );
}

/// A second land in one turn is no foregone conclusion for the bot, so the plan doesn't make
/// it one.
#[test]
fn a_plan_about_other_cards_does_not_hurry_an_additional_land() {
    let mut board = Board::new()
        .with_lands(2, "Plains")
        .with(Zone::Hand, &["Plains"]);
    board.scenario.add_enchantment_from_oracle(
        P0,
        "Wide Fields",
        "You may play an additional land on each of your turns.",
    );
    board
        .scenario
        .add_artifact_from_oracle(P0, "Old Well", "{T}: Draw a card.");
    let mut game = board.build();
    let state = game.state_mut();
    state.lands_played_this_turn = 1;
    state.players[0].lands_played_this_turn = 1;
    let alone = choices(&game, &GamePlan::default());
    assert!(alone.iter().any(|action| *action != alone[0]), "{alone:?}");
    assert_eq!(choices(&game, &plan(&[early("Grizzly Bears")])), alone);
}

/// Otherwise the games of a deck with and without its plan would go apart by chance alone.
#[test]
fn a_plan_does_not_change_how_often_the_bot_draws() {
    // An answer to nothing: the habits refuse it, and only the pass is left.
    let mut board = Board::new().with_lands(4, "Plains");
    board
        .scenario
        .add_spell_to_hand_from_oracle(
            P0,
            "Storm over the Plains",
            false,
            "Destroy all creatures your opponents control.",
        )
        .with_mana_cost(ManaCost::generic(4));
    let game = board.build();
    let state = game.state();
    let next_draw = |rules: &GamePlan| {
        let mut dice = StdRng::seed_from_u64(1);
        choose_action_with_session(state, P0, &config(2, 1), &mut dice, &session(state, rules))
            .expect("the bot has a move");
        dice.random::<u64>()
    };
    let alone = next_draw(&GamePlan::default());
    assert_eq!(next_draw(&plan(&[early("Grizzly Bears")])), alone);
    let later = save("Storm over the Plains", Until::Turn { turn: 20 });
    assert_eq!(next_draw(&plan(&[later])), alone);
}

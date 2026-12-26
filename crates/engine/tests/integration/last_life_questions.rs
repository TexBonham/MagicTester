//! CR 704.5a: a payment without a payment window ("you may pay", "unless you pay", a tax on
//! attacking, foretelling) is made automatically, with the last life if nothing else pays.
//! The engine names the answers that do so (`derived.last_life_answers`), so that the
//! question can say it before the player answers.
//!
//! The cards are the real ones from the shared fixture. Each question is reached by playing,
//! and the answer is carried out: a warning is right only if the payment takes the last life.

use engine::ai_support::legal_actions;
use engine::database::card_db::CardDatabase;
use engine::game::combat::AttackTarget;
use engine::game::derived_views::derive_views;
use engine::game::effects::attach::attach_to;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::game::scenario_db::GameScenarioDbExt;
use engine::types::actions::{GameAction, ResolutionOptionalPaymentChoice};
use engine::types::game_state::{AutoMayChoice, GameState, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;
use serde_json::Value;

use crate::support::shared_card_db;

/// The game in P0's main phase, with the cards of both players.
struct Table {
    runner: GameRunner,
    field: Vec<ObjectId>,
    hand: Vec<ObjectId>,
    their_hand: Vec<ObjectId>,
}

struct Cards<'a> {
    field: &'a [&'a str],
    hand: &'a [&'a str],
    their_field: &'a [&'a str],
    their_hand: &'a [&'a str],
}

const NOTHING: Cards<'static> = Cards {
    field: &[],
    hand: &[],
    their_field: &[],
    their_hand: &[],
};

fn table(db: &CardDatabase, life: i32, cards: Cards) -> Table {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.with_life(P0, life);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Island"; 10]);
    }
    let mut put = |player: PlayerId, names: &[&str], zone: Zone| -> Vec<ObjectId> {
        names
            .iter()
            .map(|name| scenario.add_real_card(player, name, zone, db))
            .collect()
    };
    let field = put(P0, cards.field, Zone::Battlefield);
    let hand = put(P0, cards.hand, Zone::Hand);
    put(P1, cards.their_field, Zone::Battlefield);
    let their_hand = put(P1, cards.their_hand, Zone::Hand);
    Table {
        runner: scenario.build(),
        field,
        hand,
        their_hand,
    }
}

impl Table {
    fn state(&self) -> &GameState {
        self.runner.state()
    }

    fn act(&mut self, action: GameAction) {
        let shown = format!("{action:?}");
        self.runner
            .act(action)
            .unwrap_or_else(|error| panic!("{shown}: {error:?}"));
    }

    /// Everybody passes, and nobody attacks or blocks, until something is asked.
    fn pass_to_a_question(&mut self) {
        for _ in 0..60 {
            let action = match &self.state().waiting_for {
                WaitingFor::Priority { .. } => GameAction::PassPriority,
                WaitingFor::OrderTriggers { triggers, .. } => GameAction::OrderTriggers {
                    order: (0..triggers.len()).collect(),
                },
                _ => return,
            };
            self.act(action);
        }
        panic!("nothing is asked: {:?}", self.state().waiting_for);
    }

    fn life(&self) -> i32 {
        self.state().players[0].life
    }
}

/// What the engine tells P0 about the standing question.
fn warned(state: &GameState) -> Vec<Value> {
    let derived = serde_json::to_value(derive_views(state, Some(P0))).expect("serializes");
    derived["last_life_answers"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn wire(action: &GameAction) -> Value {
    serde_json::to_value(action).expect("serializes")
}

/// A question, the answer that pays and the one that doesn't.
type Question = (Table, GameAction, GameAction);

const YES: GameAction = GameAction::DecideOptionalEffect { accept: true };
const NO: GameAction = GameAction::DecideOptionalEffect { accept: false };

/// "Whenever another creature you control with power 2 or less enters, you may pay {1}."
fn mentor_of_the_meek(db: &CardDatabase, life: i32) -> Question {
    let mut table = table(
        db,
        life,
        Cards {
            field: &["Mentor of the Meek", "Mana Confluence"],
            hand: &["Memnite"],
            ..NOTHING
        },
    );
    let memnite = table.hand[0];
    table.runner.cast(memnite).commit();
    table.pass_to_a_question();
    (table, YES, NO)
}

/// "Whenever another nontoken creature you control dies, you may pay 2 life and exile it."
fn kinzu(db: &CardDatabase, life: i32) -> Question {
    let mut table = table(
        db,
        life,
        Cards {
            field: &["Kinzu of the Bleak Coven", "Elvish Mystic", "Mountain"],
            hand: &["Shock"],
            ..NOTHING
        },
    );
    let [mystic, shock] = [table.field[1], table.hand[0]];
    table.runner.cast(shock).target_object(mystic).commit();
    table.pass_to_a_question();
    (table, YES, NO)
}

/// "When you cast this spell, any player may pay 5 life."
fn dash_hopes(db: &CardDatabase, life: i32) -> Question {
    let mut table = table(
        db,
        life,
        Cards {
            hand: &["Ornithopter"],
            their_field: &["Swamp", "Swamp"],
            their_hand: &["Dash Hopes"],
            ..NOTHING
        },
    );
    let [ours, theirs] = [table.hand[0], table.their_hand[0]];
    table.runner.cast(ours).commit();
    table.act(GameAction::PassPriority);
    table.runner.cast(theirs).target_object(ours).commit();
    table.pass_to_a_question();
    (table, YES, NO)
}

/// "When this creature enters, you may discard a card or pay {2}."
fn anthropede(db: &CardDatabase, life: i32) -> Question {
    let mut table = table(
        db,
        life,
        Cards {
            field: &[
                "Forest",
                "Forest",
                "Forest",
                "Forest",
                "Forest",
                "Mana Confluence",
            ],
            hand: &["Anthropede"],
            ..NOTHING
        },
    );
    let anthropede = table.hand[0];
    table.runner.cast(anthropede).commit();
    table.pass_to_a_question();
    let branch = |choice| GameAction::ChooseResolutionOptionalPaymentBranch { choice };
    (
        table,
        branch(ResolutionOptionalPaymentChoice::Pay { index: 1 }),
        branch(ResolutionOptionalPaymentChoice::Decline),
    )
}

/// "Counter target spell unless its controller pays {3}."
fn mana_leak_beside(db: &CardDatabase, life: i32, lands: &[&str]) -> Question {
    let mut table = table(
        db,
        life,
        Cards {
            field: lands,
            hand: &["Ornithopter"],
            their_field: &["Island", "Island"],
            their_hand: &["Mana Leak"],
        },
    );
    let [ours, theirs] = [table.hand[0], table.their_hand[0]];
    table.runner.cast(ours).commit();
    table.act(GameAction::PassPriority);
    table.runner.cast(theirs).target_object(ours).commit();
    table.pass_to_a_question();
    (
        table,
        GameAction::PayUnlessCost { pay: true },
        GameAction::PayUnlessCost { pay: false },
    )
}

fn mana_leak(db: &CardDatabase, life: i32) -> Question {
    mana_leak_beside(db, life, &["Forest", "Forest", "Mana Confluence"])
}

/// "Creatures can't attack you unless their controller pays {2} for each creature."
fn propaganda(db: &CardDatabase, life: i32) -> Question {
    let mut table = table(
        db,
        life,
        Cards {
            field: &["Grizzly Bears", "Forest", "Mana Confluence"],
            their_field: &["Propaganda"],
            ..NOTHING
        },
    );
    let bears = table.field[0];
    table.runner.advance_to_combat();
    table.act(GameAction::DeclareAttackers {
        attacks: vec![(bears, AttackTarget::Player(P1))],
        bands: vec![],
    });
    (
        table,
        GameAction::PayCombatTax { accept: true },
        GameAction::PayCombatTax { accept: false },
    )
}

/// "As this land enters, you may pay 2 life."
fn steam_vents(db: &CardDatabase, life: i32) -> Question {
    let mut table = table(
        db,
        life,
        Cards {
            hand: &["Steam Vents"],
            ..NOTHING
        },
    );
    let object_id = table.hand[0];
    let card_id = table.state().objects[&object_id].card_id;
    table.act(GameAction::PlayLand { object_id, card_id });
    (
        table,
        GameAction::ChooseReplacement { index: 0 },
        GameAction::ChooseReplacement { index: 1 },
    )
}

/// "During your turn, you may pay {2} and exile this card from your hand face down."
fn doomskar(db: &CardDatabase, life: i32) -> Question {
    let table = table(
        db,
        life,
        Cards {
            field: &["Plains", "Mana Confluence"],
            hand: &["Doomskar"],
            ..NOTHING
        },
    );
    let object_id = table.hand[0];
    let card_id = table.state().objects[&object_id].card_id;
    (
        table,
        GameAction::Foretell { object_id, card_id },
        GameAction::PassPriority,
    )
}

/// "Morph {1}{U}"
fn willbender(db: &CardDatabase, life: i32) -> Question {
    let mut table = table(
        db,
        life,
        Cards {
            field: &["Wastes", "Wastes", "Wastes", "Island", "Mana Confluence"],
            hand: &["Willbender"],
            ..NOTHING
        },
    );
    let object_id = table.hand[0];
    let card_id = table.state().objects[&object_id].card_id;
    table.act(GameAction::PlayFaceDown { object_id, card_id });
    table.runner.advance_until_stack_empty();
    for (place, land) in table.field.clone().into_iter().enumerate() {
        let state = table.runner.state_mut();
        state.objects.get_mut(&land).expect("a land").tapped = place < 3;
    }
    (
        table,
        GameAction::TurnFaceUp {
            object_id,
            x: Some(0),
        },
        GameAction::PassPriority,
    )
}

/// "Suspend 1—{R}"
fn rift_bolt(db: &CardDatabase, life: i32) -> Question {
    let table = table(
        db,
        life,
        Cards {
            field: &["Mana Confluence"],
            hand: &["Rift Bolt"],
            ..NOTHING
        },
    );
    let suspend = legal_actions(table.state())
        .into_iter()
        .find(|action| {
            matches!(action, GameAction::ActivateAbility { source_id, .. } if *source_id == table.hand[0])
        })
        .expect("Rift Bolt can be suspended");
    (table, suspend, GameAction::PassPriority)
}

/// Each question says so exactly when its payment takes the last life, and the answer "no"
/// goes on with the game.
#[test]
fn a_question_names_the_answer_that_takes_the_last_life() {
    let Some(db) = shared_card_db() else {
        return;
    };
    type Asked = fn(&CardDatabase, i32) -> Question;
    let rows: [(&str, Asked, i32); 11] = [
        ("Mentor of the Meek", mentor_of_the_meek, 1),
        ("Kinzu of the Bleak Coven", kinzu, 2),
        ("Dash Hopes", dash_hopes, 5),
        ("Anthropede", anthropede, 1),
        ("Mana Leak", mana_leak, 1),
        ("Propaganda", propaganda, 1),
        ("Steam Vents", steam_vents, 2),
        ("Doomskar", doomskar, 1),
        ("Willbender", willbender, 1),
        ("Rift Bolt", rift_bolt, 1),
        (
            "Hellkite Charger",
            |db, life| charger(db, life, &["Mana Confluence"]),
            1,
        ),
    ];
    for (name, asked, last) in rows {
        let (mut table, yes, no) = asked(db, last);
        assert_eq!(warned(table.state()), [wire(&yes)], "{name} at {last} life");
        let mut declined = GameRunner::from_state(table.state().clone());
        declined.act(no).expect("a no");
        assert_eq!(declined.state().players[0].life, last, "{name}, declined");
        assert!(
            !matches!(declined.state().waiting_for, WaitingFor::GameOver { .. }),
            "{name}, declined"
        );
        table.act(yes);
        assert_eq!(table.life(), 0, "{name}, paid with the last life");

        let (mut table, yes, _) = asked(db, last + 1);
        assert!(
            warned(table.state()).is_empty(),
            "{name} at {} life",
            last + 1
        );
        table.act(yes);
        assert_eq!(table.life(), 1, "{name}, paid with life to spare");
    }
}

/// Hellkite Charger ("Whenever this creature attacks, you may pay {5}{R}{R}.") wearing Bear
/// Umbra attacks with six Mountains and `beside`.
fn charger(db: &CardDatabase, life: i32, beside: &[&str]) -> Question {
    let mut field = vec!["Hellkite Charger", "Bear Umbra"];
    field.extend(["Mountain"; 6]);
    field.extend(beside);
    let mut table = table(
        db,
        life,
        Cards {
            field: &field,
            ..NOTHING
        },
    );
    let [charger, umbra] = [table.field[0], table.field[1]];
    attach_to(table.runner.state_mut(), umbra, charger);
    table.runner.advance_to_combat();
    table.act(GameAction::DeclareAttackers {
        attacks: vec![(charger, AttackTarget::Player(P1))],
        bands: vec![],
    });
    table.pass_to_a_question();
    (table, YES, NO)
}

/// Lands may deal more damage than there is life, so the player is asked then too, and told.
/// Another source that pays is no reason for a warning.
#[test]
fn an_optional_payment_that_takes_the_last_life_is_offered_with_the_warning() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let asked = |table: &Table| {
        matches!(
            table.state().waiting_for,
            WaitingFor::OptionalEffectChoice { .. }
        )
    };
    // The life, what stands beside six Mountains, whether the answer is named, the life left.
    let rows: [(i32, &[&str], bool, i32); 9] = [
        (1, &["Ancient Tomb"], true, -1),
        (2, &["Ancient Tomb"], true, 0),
        (3, &["Ancient Tomb"], false, 1),
        (1, &["Mana Confluence"], true, 0),
        (1, &["Ancient Tomb", "Mana Confluence"], true, 0),
        (1, &["Ancient Tomb", "Elvish Mystic"], false, 1),
        (1, &["Ancient Tomb", "Lotus Petal"], false, 1),
        (1, &["Mana Confluence", "Mountain"], false, 1),
        // Boros Signet makes two of one, and nothing here costs life.
        (1, &["Boros Signet", "Ancient Tomb"], false, 1),
    ];
    for (life, beside, named, left) in rows {
        let (mut table, yes, _) = charger(db, life, beside);
        assert!(asked(&table), "{beside:?} at {life} life");
        assert_eq!(
            !warned(table.state()).is_empty(),
            named,
            "{beside:?} at {life} life"
        );
        table.act(yes);
        assert_eq!(table.life(), left, "{beside:?} at {life} life");
    }
    let (table, ..) = charger(db, 1, &[]);
    assert!(
        !asked(&table),
        "six Mountains don't pay for {{5}}{{R}}{{R}}"
    );
}

/// "Whenever Elenda and Azor attacks, you may pay {X}{W}{U}{B}.": the amounts that take the
/// last life are named, the smaller ones aren't.
#[test]
fn the_amounts_that_take_the_last_life_are_named() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let amount = |amount| GameAction::SubmitPayAmount { amount };
    for (life, named) in [
        (3, vec![]),
        (2, vec![wire(&amount(3))]),
        (1, vec![wire(&amount(2))]),
    ] {
        let mut table = table(
            db,
            life,
            Cards {
                field: &[
                    "Elenda and Azor",
                    "Plains",
                    "Island",
                    "Swamp",
                    "Wastes",
                    "Mana Confluence",
                    "Mana Confluence",
                ],
                ..NOTHING
            },
        );
        let elenda = table.field[0];
        table.runner.advance_to_combat();
        table.act(GameAction::DeclareAttackers {
            attacks: vec![(elenda, AttackTarget::Player(P1))],
            bands: vec![],
        });
        table.pass_to_a_question();
        assert!(warned(table.state()).is_empty(), "X = 0 takes no life");
        table.act(YES);
        let WaitingFor::PayAmountChoice { max, .. } = table.state().waiting_for else {
            panic!("an amount is asked: {:?}", table.state().waiting_for);
        };
        assert_eq!(max, if life == 1 { 2 } else { 3 }, "at {life} life");
        assert_eq!(warned(table.state()), named, "at {life} life");
        table.act(amount(max));
        assert_eq!(table.life(), if life == 3 { 1 } else { 0 });
    }
}

/// CR 603.5: "yes, always" isn't a yes to the last life: the question comes again.
#[test]
fn a_remembered_yes_does_not_take_the_last_life() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let mut table = table(
        db,
        3,
        Cards {
            field: &[
                "Mentor of the Meek",
                "Mana Confluence",
                "Mana Confluence",
                "Mana Confluence",
            ],
            hand: &["Memnite", "Ornithopter", "Memnite"],
            ..NOTHING
        },
    );
    let [first, second, third] = [table.hand[0], table.hand[1], table.hand[2]];
    table.runner.cast(first).commit();
    table.pass_to_a_question();
    table.act(GameAction::DecideOptionalEffectAndRemember {
        choice: AutoMayChoice::Accept,
        scope: Default::default(),
    });
    assert_eq!(table.life(), 2);
    table.runner.cast(second).commit();
    table.runner.advance_until_stack_empty();
    assert_eq!(table.life(), 1, "the remembered yes pays");
    table.runner.cast(third).commit();
    table.pass_to_a_question();
    assert!(matches!(
        table.state().waiting_for,
        WaitingFor::OptionalEffectChoice { player: P0, .. }
    ));
    assert_eq!(warned(table.state()), [wire(&YES)]);
    table.act(NO);
    assert_eq!(table.life(), 1);
}

/// Mana Leak's {3} from random lands and artifacts at 1 to 3 life: the answer is named exactly
/// when it costs the last life, and only when nothing else pays.
#[test]
fn a_payment_is_named_exactly_when_it_takes_the_last_life_on_random_boards() {
    let Some(db) = shared_card_db() else {
        return;
    };
    const SOURCES: [&str; 9] = [
        "Forest",
        "Wastes",
        "Mana Confluence",
        "Brushland",
        "Ancient Tomb",
        "Elvish Mystic",
        "Lotus Petal",
        "Selesnya Signet",
        "Boros Signet",
    ];
    let mut dice = 0x5eed_u64;
    let mut roll = |sides: usize| {
        dice = dice
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (dice >> 33) as usize % sides
    };
    let (mut named, mut spared, mut unpaid) = (0, 0, 0);
    for _ in 0..150 {
        let life = 1 + roll(3) as i32;
        let count = 2 + roll(4);
        let lands: Vec<&str> = (0..count).map(|_| SOURCES[roll(SOURCES.len())]).collect();
        let (mut table, yes, _) = mana_leak_beside(db, life, &lands);
        let ours = table.hand[0];
        let says_so = !warned(table.state()).is_empty();
        table.act(yes);
        let board = format!("{lands:?} at {life} life: {} left", table.life());
        assert_eq!(says_so, table.life() <= 0, "{board}");
        // Each source that costs no life adds one, Brushland with {C} and a Signet with a
        // mana to start from.
        let free: Vec<&&str> = lands
            .iter()
            .filter(|land| !matches!(**land, "Mana Confluence" | "Ancient Tomb"))
            .collect();
        if free.len() >= 3 && free.iter().any(|land| !land.ends_with("Signet")) {
            assert!(!says_so, "something else pays: {board}");
        }
        if says_so {
            named += 1;
        } else if table.state().objects[&ours].zone == Zone::Stack {
            spared += 1;
        } else {
            unpaid += 1;
        }
    }
    assert!(
        named > 10 && spared > 30 && unpaid > 10,
        "{named} named, {spared} paid otherwise, {unpaid} not payable"
    );
}

/// The warning is for the player who answers, and for nobody else.
#[test]
fn only_the_player_who_answers_is_told() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let (table, yes, _) = mana_leak(db, 1);
    assert_eq!(warned(table.state()), [wire(&yes)]);
    for viewer in [Some(P1), None] {
        let derived = serde_json::to_value(derive_views(table.state(), viewer)).expect("it");
        assert_eq!(derived.get("last_life_answers"), None, "{viewer:?}");
    }
}

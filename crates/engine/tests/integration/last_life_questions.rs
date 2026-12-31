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
use engine::game::last_life::{answers_for_the_last_life, takes_the_last_life};
use engine::game::perf_counters::count_automatic_payments;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::game::scenario_db::GameScenarioDbExt;
use engine::types::ability::TargetRef;
use engine::types::actions::{GameAction, ResolutionOptionalPaymentChoice};
use engine::types::game_state::{
    AutoMayChoice, CastPaymentMode, GameState, ShardChoice, WaitingFor,
};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost, ManaCostShard};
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
    graveyard: &'a [&'a str],
}

const NOTHING: Cards<'static> = Cards {
    field: &[],
    hand: &[],
    their_field: &[],
    their_hand: &[],
    graveyard: &[],
};

fn table(db: &CardDatabase, life: i32, cards: Cards) -> Table {
    table_at(Phase::PreCombatMain, db, life, cards)
}

fn table_at(phase: Phase, db: &CardDatabase, life: i32, cards: Cards) -> Table {
    let mut scenario = GameScenario::new();
    scenario.at_phase(phase);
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
    put(P0, cards.graveyard, Zone::Graveyard);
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

    /// The answer that pays, and life for each pip that is asked about after it: with `named`
    /// answers that take the last life.
    fn pay(&mut self, answer: GameAction, named: usize) {
        self.act(answer);
        if let WaitingFor::PhyrexianPayment { shards, .. } = &self.state().waiting_for {
            let choices = vec![ShardChoice::PayLife; shards.len()];
            assert_eq!(warned(self.state()).len(), named, "the pips");
            self.act(GameAction::SubmitPhyrexianChoices { choices });
        }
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
            ..NOTHING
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
    let lands = ["Wastes", "Wastes", "Wastes", "Island", "Mana Confluence"];
    face_down(db, life, &lands, "Willbender")
}

/// `card` lies face down, paid for with the first three of `lands`.
fn face_down(db: &CardDatabase, life: i32, lands: &[&str], card: &str) -> Question {
    let mut table = table(
        db,
        life,
        Cards {
            field: lands,
            hand: &[card],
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

/// "({R/P} can be paid with either {R} or 2 life.)"
fn gut_shot(db: &CardDatabase, life: i32) -> Question {
    phyrexian(db, life, &[], "Gut Shot", 1)
}

/// {1}{B/P}{B/P}: the land's life is paid first, then 4 for the pips.
fn dismember(db: &CardDatabase, life: i32) -> Question {
    phyrexian(db, life, &["Mana Confluence"], "Dismember", 2)
}

fn phyrexian(db: &CardDatabase, life: i32, lands: &[&str], card: &str, pips: usize) -> Question {
    let mut table = table(
        db,
        life,
        Cards {
            field: lands,
            hand: &[card],
            their_field: &["Grizzly Bears"],
            ..NOTHING
        },
    );
    let spell = table.hand[0];
    let bears = *table.state().battlefield.last().expect("the Bears");
    let card_id = table.state().objects[&spell].card_id;
    table.act(GameAction::CastSpell {
        object_id: spell,
        card_id,
        targets: vec![],
        payment_mode: Default::default(),
    });
    if matches!(
        table.state().waiting_for,
        WaitingFor::TargetSelection { .. }
    ) {
        table.act(GameAction::ChooseTarget {
            target: Some(TargetRef::Object(bears)),
        });
    }
    let choices = vec![ShardChoice::PayLife; pips];
    (
        table,
        GameAction::SubmitPhyrexianChoices { choices },
        GameAction::CancelCast,
    )
}

/// "As an additional cost to cast green permanent spells, you may pay 2 life."
fn defiler_of_vigor(db: &CardDatabase, life: i32) -> Question {
    let mut table = table(
        db,
        life,
        Cards {
            field: &["Defiler of Vigor", "Forest", "Forest"],
            hand: &["Grizzly Bears"],
            ..NOTHING
        },
    );
    let object_id = table.hand[0];
    let card_id = table.state().objects[&object_id].card_id;
    table.act(GameAction::CastSpell {
        object_id,
        card_id,
        targets: vec![],
        payment_mode: Default::default(),
    });
    (
        table,
        GameAction::DecideOptionalCost { index: 0 },
        GameAction::DecideOptionalCost { index: 1 },
    )
}

/// "{T}, Pay 1 life, Sacrifice this land: Search your library for an Island or Swamp card"
fn polluted_delta(db: &CardDatabase, life: i32) -> Question {
    activated(db, life, &["Polluted Delta"])
}

/// "{B}, Pay 2 life: Draw a card."
fn greed(db: &CardDatabase, life: i32) -> Question {
    activated(db, life, &["Greed", "Swamp"])
}

/// "Pay half your life, rounded up: This enchantment becomes a 4/4"
fn lurking_evil(db: &CardDatabase, life: i32) -> Question {
    activated(db, life, &["Lurking Evil"])
}

fn activated(db: &CardDatabase, life: i32, field: &[&str]) -> Question {
    let table = table(db, life, Cards { field, ..NOTHING });
    let activate = legal_actions(table.state())
        .into_iter()
        .find(|action| {
            matches!(action, GameAction::ActivateAbility { source_id, .. } if *source_id == table.field[0])
        })
        .expect("the ability can be activated");
    (table, activate, GameAction::PassPriority)
}

/// "Morph—Pay 5 life."
fn zombie_cutthroat(db: &CardDatabase, life: i32) -> Question {
    face_down(
        db,
        life,
        &["Wastes", "Wastes", "Wastes"],
        "Zombie Cutthroat",
    )
}

/// "Suspend 2—{1}{B}", and "For each {B} in a cost, you may pay 2 life rather than pay that mana."
fn krrik(db: &CardDatabase, life: i32) -> Question {
    let table = table(
        db,
        life,
        Cards {
            field: &["K'rrik, Son of Yawgmoth", "Wastes", "Wastes"],
            hand: &["Profane Tutor"],
            ..NOTHING
        },
    );
    let suspend = legal_actions(table.state())
        .into_iter()
        .find(|action| {
            matches!(action, GameAction::ActivateAbility { source_id, .. } if *source_id == table.hand[0])
        })
        .expect("Profane Tutor can be suspended");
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
    let rows: [(&str, Asked, i32); 19] = [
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
        ("Gut Shot", gut_shot, 2),
        ("Dismember", dismember, 5),
        ("Defiler of Vigor", defiler_of_vigor, 2),
        ("Zombie Cutthroat", zombie_cutthroat, 5),
        ("Polluted Delta", polluted_delta, 1),
        ("Greed", greed, 2),
        ("Lurking Evil", lurking_evil, 1),
        ("K'rrik, Son of Yawgmoth", krrik, 2),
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
        table.pay(yes, 1);
        assert_eq!(table.life(), 0, "{name}, paid with the last life");

        let (mut table, yes, _) = asked(db, last + 1);
        assert!(
            warned(table.state()).is_empty(),
            "{name} at {} life",
            last + 1
        );
        table.pay(yes, 0);
        assert_eq!(table.life(), 1, "{name}, paid with life to spare");
    }
}

/// Underworld Breach: "The escape cost is equal to the card's mana cost plus exile three other
/// cards from your graveyard." The life for a pip of such a spell is paid after its mana, and
/// the payment picks sources that leave it.
#[test]
fn a_pip_of_an_escaped_spell_counts_what_its_mana_leaves() {
    let Some(db) = shared_card_db() else {
        return;
    };
    // Phyrexian Metamorph, {3}{U/P}: the life, what makes {3}, whether the answer is named, the
    // life left.
    let rows: [(i32, &[&str], bool, i32); 4] = [
        (2, &["Wastes", "Wastes", "Wastes"], true, 0),
        (3, &["Wastes", "Wastes", "Wastes"], false, 1),
        // "{T}: Add {C}{C}. This land deals 2 damage to you."
        (4, &["Wastes", "Ancient Tomb"], true, 0),
        (4, &["Wastes", "Ancient Tomb", "Black Lotus"], false, 2),
    ];
    for (life, sources, named, left) in rows {
        let field = [&["Underworld Breach"], sources].concat();
        let mut table = table(
            db,
            life,
            Cards {
                field: &field,
                graveyard: &["Phyrexian Metamorph", "Island", "Island", "Island"],
                ..NOTHING
            },
        );
        let row = format!("{sources:?} at {life} life");
        let cast = legal_actions(table.state())
            .into_iter()
            .find(|action| matches!(action, GameAction::CastSpell { .. }))
            .unwrap_or_else(|| panic!("{row}: Phyrexian Metamorph escapes"));
        table.act(cast);
        let yes = GameAction::SubmitPhyrexianChoices {
            choices: vec![ShardChoice::PayLife],
        };
        let said: Vec<Value> = named.then(|| wire(&yes)).into_iter().collect();
        assert_eq!(warned(table.state()), said, "{row}");
        table.act(yes);
        let WaitingFor::PayCost { choices, count, .. } = &table.state().waiting_for else {
            panic!("{row}: {:?}", table.state().waiting_for);
        };
        let cards = choices[choices.len() - count..].to_vec();
        table.act(GameAction::SelectCards { cards });
        assert_eq!(table.life(), left, "{row}");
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

/// `card` with "Suspend X" in hand and `field` in play, up to the question for X.
fn suspend_x(
    db: &CardDatabase,
    life: i32,
    card: &str,
    field: &[&str],
    payment_mode: CastPaymentMode,
) -> Table {
    let mut table = table(
        db,
        life,
        Cards {
            field,
            hand: &[card],
            ..NOTHING
        },
    );
    let suspend = legal_actions(table.state())
        .into_iter()
        .find_map(|action| match action {
            GameAction::ActivateAbility {
                source_id,
                ability_index,
                ..
            } if source_id == table.hand[0] => Some(GameAction::ActivateAbility {
                source_id,
                ability_index,
                payment_mode,
            }),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{card} can be suspended"));
    table.act(suspend);
    table
}

fn largest_x(table: &Table) -> u32 {
    let WaitingFor::ChooseXValue { min: 1, max, .. } = table.state().waiting_for else {
        panic!("X is asked: {:?}", table.state().waiting_for);
    };
    max
}

fn x(value: u32) -> GameAction {
    GameAction::ChooseX { value }
}

/// Detritivore, "Suspend X—{X}{3}{R}. X can't be 0.": its mana is paid without a payment window,
/// so each X that only the last life pays for is named, and no other.
#[test]
fn the_x_of_a_suspended_card_is_named_where_it_takes_the_last_life() {
    let Some(db) = shared_card_db() else {
        return;
    };
    // The life, what stands beside five Mountains, the largest X, the named ones, and the life
    // that the largest leaves.
    let rows: [(i32, &str, u32, &[u32], i32); 6] = [
        (1, "Mana Confluence", 2, &[2], 0),
        (2, "Mana Confluence", 2, &[], 1),
        (1, "Ancient Tomb", 3, &[2, 3], -1),
        (2, "Ancient Tomb", 3, &[2, 3], 0),
        (3, "Ancient Tomb", 3, &[], 1),
        (1, "Wastes", 2, &[], 1),
    ];
    for (life, beside, largest, named, left) in rows {
        let row = format!("{beside} at {life} life");
        let mut field = vec!["Mountain"; 5];
        field.push(beside);
        let table = suspend_x(db, life, "Detritivore", &field, CastPaymentMode::Auto);
        assert_eq!(largest_x(&table), largest, "{row}");
        let said: Vec<Value> = named.iter().map(|&value| wire(&x(value))).collect();
        assert_eq!(warned(table.state()), said, "{row}");
        for value in 1..=largest {
            let mut paid = GameRunner::from_state(table.state().clone());
            paid.act(x(value)).expect("an X on offer");
            let after = paid.state().players[0].life;
            assert_eq!(after <= 0, named.contains(&value), "{row}, X = {value}");
            if value == largest {
                assert_eq!(after, left, "{row}, X = {value}");
            }
        }
    }
}

/// K'rrik, Son of Yawgmoth: each {B} can be paid with 2 life. For Roiling Horror, "Suspend
/// X—{X}{B}{B}{B}", four lands pay for X = 1, and for X = 2 beside one {B} paid so.
#[test]
fn the_x_of_a_suspended_card_counts_the_life_for_its_symbols() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let field = [
        "K'rrik, Son of Yawgmoth",
        "Swamp",
        "Swamp",
        "Swamp",
        "Wastes",
    ];
    for (life, named) in [(2, vec![wire(&x(2))]), (3, vec![])] {
        let mut table = suspend_x(db, life, "Roiling Horror", &field, CastPaymentMode::Auto);
        assert_eq!(largest_x(&table), 2, "at {life} life");
        assert_eq!(warned(table.state()), named, "at {life} life");
        table.act(x(2));
        table.act(GameAction::SubmitPhyrexianChoices {
            choices: vec![
                ShardChoice::PayLife,
                ShardChoice::PayMana,
                ShardChoice::PayMana,
            ],
        });
        assert_eq!(table.life(), life - 2);
    }
}

/// Where the player pays by hand, the lands say what they cost: for a spell, and for a card
/// that is suspended so.
#[test]
fn an_x_that_is_paid_by_hand_is_not_named() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let asked_to_pay = |table: &Table| {
        matches!(table.state().waiting_for, WaitingFor::ManaPayment { .. }) && table.life() == 1
    };

    let mut field = vec!["Mountain"; 5];
    field.push("Mana Confluence");
    let mut table = suspend_x(db, 1, "Detritivore", &field, CastPaymentMode::Manual);
    assert_eq!(largest_x(&table), 2);
    assert!(warned(table.state()).is_empty());
    table.act(x(2));
    assert!(asked_to_pay(&table), "{:?}", table.state().waiting_for);

    // Chalice of the Void, {X}{X}.
    let mut table = self::table(
        db,
        1,
        Cards {
            field: &["Wastes", "Mana Confluence"],
            hand: &["Chalice of the Void"],
            ..NOTHING
        },
    );
    let object_id = table.hand[0];
    let card_id = table.state().objects[&object_id].card_id;
    table.act(GameAction::CastSpell {
        object_id,
        card_id,
        targets: vec![],
        payment_mode: CastPaymentMode::Auto,
    });
    assert!(matches!(
        table.state().waiting_for,
        WaitingFor::ChooseXValue { max: 1, .. }
    ));
    assert!(warned(table.state()).is_empty());
    table.act(x(1));
    assert!(asked_to_pay(&table), "{:?}", table.state().waiting_for);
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

/// Sylvan Library: "For each of those cards, pay 4 life or put the card on top of your library."
/// Every selection that keeps too many cards is named.
#[test]
fn the_cards_that_are_kept_for_the_last_life_are_named() {
    let Some(db) = shared_card_db() else {
        return;
    };
    for (life, kept) in [(9, None), (8, Some(2)), (5, None), (4, Some(1))] {
        let mut table = table_at(
            Phase::Upkeep,
            db,
            life,
            Cards {
                field: &["Sylvan Library"],
                ..NOTHING
            },
        );
        table.pass_to_a_question();
        assert!(warned(table.state()).is_empty(), "drawing costs no life");
        table.act(YES);
        let WaitingFor::DrawnThisTurnTopdeckChoice { cards, count, .. } =
            table.state().waiting_for.clone()
        else {
            panic!("cards are chosen: {:?}", table.state().waiting_for);
        };
        let deadly: Vec<Value> = match kept {
            None => vec![],
            Some(kept) if kept == count => vec![wire(&GameAction::SelectCards { cards: vec![] })],
            Some(_) => cards
                .iter()
                .map(|&card| wire(&GameAction::SelectCards { cards: vec![card] }))
                .collect(),
        };
        assert_eq!(warned(table.state()), deadly, "at {life} life");
        if let Some(kept) = kept {
            let cards = cards[..count - kept].to_vec();
            table.act(GameAction::SelectCards { cards });
            assert_eq!(table.life(), 0, "at {life} life");
        }
    }
}

/// "unless that creature's controller has Blazing Salvo deal 5 damage to them": no life is paid,
/// and the last can be lost all the same.
#[test]
fn damage_instead_of_a_payment_is_named_when_it_kills() {
    for (life, deadly) in [(6, false), (5, true), (2, true)] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        scenario.with_life(P0, life);
        let bears = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
        scenario.add_basic_land(P1, ManaColor::Red);
        let salvo = scenario
            .add_spell_to_hand_from_oracle(
                P1,
                "Blazing Salvo",
                true,
                "Blazing Salvo deals 3 damage to target creature unless that creature's controller \
                 has Blazing Salvo deal 5 damage to them.",
            )
            .with_mana_cost(ManaCost::Cost {
                shards: vec![ManaCostShard::Red],
                generic: 0,
            })
            .id();
        let mut runner = scenario.build();
        runner.act(GameAction::PassPriority).expect("a pass");
        runner.cast(salvo).target_object(bears).commit();
        while matches!(runner.state().waiting_for, WaitingFor::Priority { .. }) {
            runner.act(GameAction::PassPriority).expect("a pass");
        }
        assert!(
            matches!(runner.state().waiting_for, WaitingFor::UnlessPayment { .. }),
            "{:?}",
            runner.state().waiting_for
        );
        let yes = GameAction::PayUnlessCost { pay: true };
        let named = if deadly { vec![wire(&yes)] } else { vec![] };
        assert_eq!(warned(runner.state()), named, "at {life} life");
        runner.act(yes).expect("a yes");
        assert_eq!(runner.state().players[0].life, life - 5);
    }
}

/// War Room under a commander of three colors: "{3}, {T}, Pay life equal to the number of colors in
/// your commanders' color identity: Draw a card."
fn war_room(db: &CardDatabase, life: i32) -> Question {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.with_life(P0, life);
    scenario.with_library_top(P0, &["Island"; 10]);
    let elenda = scenario.add_real_card(P0, "Elenda and Azor", Zone::Battlefield, db);
    scenario.with_commander(elenda);
    let war_room = scenario
        .add_land_from_oracle(
            P0,
            "War Room",
            "{T}: Add {C}.\n{3}, {T}, Pay life equal to the number of colors in your commanders' \
             color identity: Draw a card.",
        )
        .id();
    for _ in 0..3 {
        scenario.add_real_card(P0, "Wastes", Zone::Battlefield, db);
    }
    let table = Table {
        runner: scenario.build(),
        field: vec![war_room],
        hand: vec![],
        their_hand: vec![],
    };
    let draw = legal_actions(table.state())
        .into_iter()
        .find(|action| {
            matches!(action, GameAction::ActivateAbility { source_id, ability_index: 1, .. } if *source_id == war_room)
        })
        .expect("War Room draws");
    (table, draw, GameAction::PassPriority)
}

/// The life that War Room asks for is counted on the board, so it is known without a trial.
#[test]
fn a_life_cost_that_depends_on_the_board_is_named() {
    let Some(db) = shared_card_db() else {
        return;
    };
    for (life, deadly) in [(4, false), (3, true)] {
        let (mut table, draw, _) = war_room(db, life);
        let named = if deadly { vec![wire(&draw)] } else { vec![] };
        assert_eq!(warned(table.state()), named, "at {life} life");
        table.act(draw);
        assert_eq!(table.life(), life - 3);
    }
}

/// With life to spare the check tries no payment, for one amount of mana or for a hundred. Where
/// life is short, it halves its way to the first amount that takes the last.
#[test]
fn the_check_tries_no_payment_while_life_is_long() {
    let Some(db) = shared_card_db() else {
        return;
    };
    let trials = |state: &GameState| count_automatic_payments(|| answers_for_the_last_life(state));
    type Asked = fn(&CardDatabase, i32) -> Question;
    let rows: [(&str, Asked); 10] = [
        ("Mentor of the Meek", mentor_of_the_meek),
        ("Anthropede", anthropede),
        ("Mana Leak", mana_leak),
        ("Propaganda", propaganda),
        ("Doomskar", doomskar),
        ("Willbender", willbender),
        ("Dismember", dismember),
        ("K'rrik, Son of Yawgmoth", krrik),
        ("Lurking Evil", lurking_evil),
        ("War Room", war_room),
    ];
    for (name, asked) in rows {
        let (table, ..) = asked(db, 40);
        let (named, tried) = trials(table.state());
        assert_eq!((named.len(), tried), (0, 0), "{name}");
    }

    let amounts = |life: i32| {
        let mut lands = vec![
            "Elenda and Azor",
            "Mana Confluence",
            "Swamp",
            "Island",
            "Plains",
        ];
        lands.extend(["Wastes"; 60]);
        let mut table = table(
            db,
            life,
            Cards {
                field: &lands,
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
        table.act(YES);
        table
    };
    let (named, tried) = trials(amounts(40).state());
    assert_eq!((named.len(), tried), (0, 0), "sixty amounts at 40 life");
    let mut lands = vec!["Mountain", "Mana Confluence"];
    lands.extend(["Wastes"; 60]);
    let suspended = |life| suspend_x(db, life, "Detritivore", &lands, CastPaymentMode::Auto);
    let (named, tried) = trials(suspended(40).state());
    assert_eq!((named.len(), tried), (0, 0), "an X up to 58 at 40 life");
    assert_eq!(trials(suspended(1).state()).0, [x(58)]);
    let table = amounts(1);
    let (named, tried) = trials(table.state());
    assert_eq!(named, [GameAction::SubmitPayAmount { amount: 61 }]);
    let last = GameAction::SubmitPayAmount { amount: 61 };
    let (_, once) = count_automatic_payments(|| takes_the_last_life(table.state(), &last));
    assert_eq!(
        once, 2,
        "reach-guard: with the last life held back, and with it"
    );
    assert!((1..=10).contains(&tried), "{tried} payments for 62 amounts");
}

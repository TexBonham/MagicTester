//! The bot doesn't aim harm at its own spells and permanents without a reason.
//!
//! In 200 games of public decks against an opponent who only plays lands the bot cast 61
//! counterspells, 59 of them at its own spells and abilities. The fixtures parse the printed Oracle
//! texts, and every test asks the scored path that the chooser samples from, at every
//! difficulty: a level that samples widely (Easy) takes any candidate that is only a
//! little worse than passing.

use engine::ai_support::candidate_actions;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::game::scenario_db::GameScenarioDbExt;
use engine::types::ability::TargetRef;
use engine::types::actions::{CastChoice, GameAction};
use engine::types::game_state::{CastOfferKind, CastPaymentMode, GameState, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost, ManaCostShard};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;
use rand::rngs::SmallRng;
use rand::SeedableRng;

use crate::config::{create_config, AiConfig, AiDifficulty, Platform};
use crate::search::{choose_action, score_candidates};
use crate::test_support::shared_integration_card_db;

const DIFFICULTIES: [AiDifficulty; 6] = [
    AiDifficulty::VeryEasy,
    AiDifficulty::Easy,
    AiDifficulty::Medium,
    AiDifficulty::Hard,
    AiDifficulty::VeryHard,
    AiDifficulty::CEDH,
];

/// A counterspell as printed, for `generic` and that many blue mana.
struct Counter {
    name: &'static str,
    generic: u32,
    shards: &'static [ManaCostShard],
    oracle: &'static str,
}

const U: ManaCostShard = ManaCostShard::Blue;
const X: ManaCostShard = ManaCostShard::X;

const COUNTERSPELL: Counter = Counter {
    name: "Counterspell",
    generic: 0,
    shards: &[U, U],
    oracle: "Counter target spell.",
};
const AN_OFFER: Counter = Counter {
    name: "An Offer You Can't Refuse",
    generic: 0,
    shards: &[U],
    oracle: "Counter target noncreature spell. Its controller creates two Treasure tokens. (They're artifacts with \"{T}, Sacrifice this token: Add one mana of any color.\")",
};
const SWAN_SONG: Counter = Counter {
    name: "Swan Song",
    generic: 0,
    shards: &[U],
    oracle: "Counter target enchantment, instant, or sorcery spell. Its controller creates a 2/2 blue Bird creature token with flying.",
};
const REFUTE: Counter = Counter {
    name: "Refute",
    generic: 1,
    shards: &[U, U],
    oracle: "Counter target spell. Draw a card, then discard a card.",
};
const DISMISS: Counter = Counter {
    name: "Dismiss",
    generic: 2,
    shards: &[U, U],
    oracle: "Counter target spell.\nDraw a card.",
};
const ARCANE_DENIAL: Counter = Counter {
    name: "Arcane Denial",
    generic: 1,
    shards: &[U],
    oracle: "Counter target spell. Its controller may draw up to two cards at the beginning of the next turn's upkeep.\nYou draw a card at the beginning of the next turn's upkeep.",
};
const CONDESCEND: Counter = Counter {
    name: "Condescend",
    generic: 0,
    shards: &[X, U],
    oracle: "Counter target spell unless its controller pays {X}. Scry 2. (Look at the top two cards of your library, then put any number of them on the bottom and the rest on top in any order.)",
};
const POWER_SINK: Counter = Counter {
    name: "Power Sink",
    generic: 0,
    shards: &[X, U],
    oracle: "Counter target spell unless its controller pays {X}. If that player doesn't, they tap all lands with mana abilities they control and lose all unspent mana.",
};
fn blue(generic: u32, shards: &[ManaCostShard]) -> ManaCost {
    ManaCost::Cost {
        generic,
        shards: shards.to_vec(),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum OwnSpell {
    Creature,
    Sorcery,
}

/// The bot's main phase: `counter` in hand, eight Islands, and its own spell just cast, so
/// that the bot has priority over it. The opponent has two lands and has done nothing.
fn own_spell_on_the_stack(counter: &Counter, own: OwnSpell) -> (GameRunner, ObjectId, ObjectId) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for _ in 0..8 {
        scenario.add_basic_land(P0, ManaColor::Blue);
    }
    for player in [P0, P1] {
        for name in ["First", "Second", "Third", "Fourth"] {
            scenario.add_card_to_library_top(player, name);
        }
    }
    scenario.add_basic_land(P1, ManaColor::Green);
    let counter = scenario
        .add_spell_to_hand_from_oracle(P0, counter.name, true, counter.oracle)
        .with_mana_cost(blue(counter.generic, counter.shards))
        .id();
    let own = match own {
        OwnSpell::Creature => scenario
            .add_creature_to_hand(P0, "Made-up Drake", 3, 3)
            .with_mana_cost(blue(1, &[U]))
            .id(),
        OwnSpell::Sorcery => scenario
            .add_spell_to_hand_from_oracle(P0, "Divination", false, "Draw two cards.")
            .with_mana_cost(blue(2, &[U]))
            .id(),
    };
    let mut runner = scenario.build();
    runner.cast(own).commit();
    let state = runner.state();
    assert!(
        matches!(state.waiting_for, WaitingFor::Priority { player: P0 })
            && state.stack.iter().any(|entry| entry.id == own),
        "reach guard: the bot has priority over its own spell"
    );
    assert!(
        candidate_actions(state)
            .iter()
            .any(|candidate| casts(&candidate.action, counter)),
        "reach guard: the engine offers the cast"
    );
    (runner, counter, own)
}

fn casts(action: &GameAction, spell: ObjectId) -> bool {
    matches!(action, GameAction::CastSpell { object_id, .. } if *object_id == spell)
}

fn config(difficulty: AiDifficulty) -> AiConfig {
    create_config(difficulty, Platform::Native).into_measurement(1)
}

/// How likely each difficulty picks an action that `is_it` accepts, from the scores and
/// the temperature that its chooser samples with.
fn chance(state: &GameState, difficulty: AiDifficulty, is_it: impl Fn(&GameAction) -> bool) -> f64 {
    let config = config(difficulty);
    let scored = score_candidates(state, P0, &config);
    let best = scored
        .iter()
        .map(|(_, score)| *score)
        .fold(f64::NEG_INFINITY, f64::max);
    let weight = |score: f64| ((score - best) / config.temperature).exp();
    let total: f64 = scored.iter().map(|(_, score)| weight(*score)).sum();
    scored
        .iter()
        .filter(|(action, _)| is_it(action))
        .map(|(_, score)| weight(*score) / total)
        .sum()
}

#[test]
fn a_counterspell_is_not_cast_at_an_own_spell_at_any_difficulty() {
    let mut wrong = Vec::new();
    for (counter, own) in [
        (&COUNTERSPELL, OwnSpell::Creature),
        (&AN_OFFER, OwnSpell::Sorcery),
        (&SWAN_SONG, OwnSpell::Sorcery),
        (&REFUTE, OwnSpell::Creature),
        (&DISMISS, OwnSpell::Creature),
        (&ARCANE_DENIAL, OwnSpell::Creature),
        (&CONDESCEND, OwnSpell::Creature),
        (&POWER_SINK, OwnSpell::Creature),
    ] {
        let (runner, id, _) = own_spell_on_the_stack(counter, own);
        for difficulty in DIFFICULTIES {
            let chance = chance(runner.state(), difficulty, |action| casts(action, id));
            if chance > 0.0 {
                wrong.push(format!("{} at {difficulty:?}: {chance:.3}", counter.name));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The same through the entry point of the games, at the level that the tested deck plays at.
#[test]
fn easy_lets_its_own_spells_resolve() {
    for (counter, own) in [
        (&COUNTERSPELL, OwnSpell::Creature),
        (&AN_OFFER, OwnSpell::Sorcery),
        (&REFUTE, OwnSpell::Creature),
    ] {
        let (runner, id, _) = own_spell_on_the_stack(counter, own);
        let casts = (0..40)
            .filter(|&seed| {
                let mut rng = SmallRng::seed_from_u64(seed);
                choose_action(runner.state(), P0, &config(AiDifficulty::Easy), &mut rng)
                    .is_some_and(|action| casts(&action, id))
            })
            .count();
        assert_eq!(casts, 0, "{}: {casts} of 40 seeds", counter.name);
    }
}

// ---- Own things as the only targets of other harm, and the reasons that allow it ----

/// The bot's main phase with ten lands of all colors and `spell` ({1}{U}) in hand.
/// `things` are made before the board is built.
fn board(spell: (&str, &str), things: impl FnOnce(&mut GameScenario)) -> (GameRunner, ObjectId) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for _ in 0..10 {
        scenario.add_basic_land(P0, ManaColor::Blue);
    }
    for player in [P0, P1] {
        for name in ["First", "Second", "Third", "Fourth"] {
            scenario.add_card_to_library_top(player, name);
        }
    }
    things(&mut scenario);
    let (name, oracle) = spell;
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, name, true, oracle)
        .with_mana_cost(blue(1, &[U]))
        .id();
    (scenario.build(), spell)
}

fn offers(state: &GameState, is_it: impl Fn(&GameAction) -> bool) -> bool {
    candidate_actions(state)
        .iter()
        .any(|candidate| is_it(&candidate.action))
}

fn own_creature(scenario: &mut GameScenario) {
    scenario.add_creature(P0, "Own Ogre", 3, 3);
}

fn own_artifact(scenario: &mut GameScenario) {
    scenario.add_artifact_from_oracle(P0, "Own Rock", "{T}: Add {C}.");
}

const MURDER: (&str, &str) = ("Murder", "Destroy target creature.");
const PATH: (&str, &str) = ("Path to Exile", "Exile target creature. Its controller may search their library for a basic land card, put that card onto the battlefield tapped, then shuffle.");
/// Its card comes back with the draw, but the mana of the creature is spent twice.
const REPULSE: (&str, &str) = (
    "Made-up Repulse",
    "Return target nonland permanent to its owner's hand.\nDraw a card.",
);
const DISPERSE: (&str, &str) = (
    "Disperse",
    "Return target nonland permanent to its owner's hand.",
);

#[test]
fn a_harmful_spell_is_not_cast_when_only_own_things_can_be_hit() {
    // The gate already refused those whose filter is creatures only.
    let mut wrong = Vec::new();
    for spell in [
        MURDER,
        PATH,
        DISPERSE,
        REPULSE,
        ("Breathe Your Last", "Destroy target creature or planeswalker. You gain 1 life for each of its colors."),
        ("Hero's Downfall", "Destroy target creature or planeswalker."),
        ("Stroke of Midnight", "Destroy target nonland permanent. Its controller creates a 1/1 white Human creature token."),
        ("Withering Torment", "Destroy target creature or enchantment. You lose 2 life."),
        ("Lightning Strike", "Lightning Strike deals 3 damage to target creature."),
        ("Commit", "Put target spell or nonland permanent into its owner's library second from the top."),
        ("Made-up Freeze", "Tap target creature."),
        ("Made-up Wither", "Target creature gets -3/-3 until end of turn."),
        ("Day of Judgment", "Destroy all creatures."),
        ("Made-up Deluge", "All creatures get -3/-3 until end of turn."),
    ] {
        let (runner, id) = board(spell, |scenario| {
            own_creature(scenario);
            own_artifact(scenario);
        });
        assert!(
            offers(runner.state(), |action| casts(action, id)),
            "reach guard: {}",
            spell.0
        );
        for difficulty in DIFFICULTIES {
            let chance = chance(runner.state(), difficulty, |action| casts(action, id));
            if chance > 0.0 {
                wrong.push(format!("{} at {difficulty:?}: {chance:.3}", spell.0));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_spell_that_also_gives_an_opponent_a_card_has_no_other_point() {
    let gift = (
        "Made-up Gift",
        "Destroy target nonland permanent. Target opponent draws a card.",
    );
    let (runner, id) = board(gift, own_artifact);
    let chance = chance(runner.state(), AiDifficulty::Easy, |action| {
        casts(action, id)
    });
    assert_eq!(chance, 0.0);
}

/// By Force: how many artifacts are destroyed is open until X is chosen, but not whose.
#[test]
fn an_open_number_of_targets_is_no_excuse() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for _ in 0..4 {
        scenario.add_basic_land(P0, ManaColor::Blue);
    }
    own_artifact(&mut scenario);
    let by_force = scenario
        .add_spell_to_hand_from_oracle(P0, "By Force", false, "Destroy X target artifacts.")
        .with_mana_cost(blue(0, &[X, U]))
        .id();
    let runner = scenario.build();
    assert!(
        offers(runner.state(), |action| casts(action, by_force)),
        "reach guard"
    );
    let chance = chance(runner.state(), AiDifficulty::Easy, |action| {
        casts(action, by_force)
    });
    assert_eq!(chance, 0.0);
}

#[test]
fn the_same_spells_are_cast_at_an_opponents_things() {
    for spell in [
        MURDER,
        PATH,
        DISPERSE,
        ("Hero's Downfall", "Destroy target creature or planeswalker."),
        ("Stroke of Midnight", "Destroy target nonland permanent. Its controller creates a 1/1 white Human creature token."),
        ("Lightning Strike", "Lightning Strike deals 3 damage to target creature."),
        ("Commit", "Put target spell or nonland permanent into its owner's library second from the top."),
        ("Day of Judgment", "Destroy all creatures."),
    ] {
        let (runner, id) = board(spell, |scenario| {
            own_creature(scenario);
            scenario.add_creature(P1, "Their Ogre", 3, 3);
        });
        let chance = chance(runner.state(), AiDifficulty::Easy, |action| casts(action, id));
        assert!(chance > 0.0, "{}", spell.0);
    }
}

struct Reason {
    why: &'static str,
    spell: (&'static str, &'static str),
    things: fn(&mut GameScenario),
}

#[test]
fn a_harmful_spell_at_an_own_thing_stays_possible_with_a_reason() {
    for Reason { why, spell, things } in [
        Reason {
            why: "the card says so",
            spell: (
                "Made-up Rescue",
                "Return target permanent you control to its owner's hand.",
            ),
            things: own_creature,
        },
        Reason {
            why: "it comes back at once",
            spell: (
                "Made-up Flicker",
                "Exile target nonland permanent, then return that card to the battlefield under its owner's control.",
            ),
            things: own_creature,
        },
        Reason {
            why: "it draws a card and enters again with a trigger",
            spell: REPULSE,
            things: |scenario| {
                scenario.add_creature_from_oracle(
                    P0,
                    "Elvish Visionary",
                    1,
                    1,
                    "When this creature enters, draw a card.",
                );
            },
        },
        Reason {
            why: "a tapped creature costs less than the card that it draws",
            spell: (
                "Made-up Chill",
                "Tap target artifact or creature.\nDraw a card.",
            ),
            things: own_creature,
        },
    ] {
        let (runner, id) = board(spell, things);
        let chance = chance(runner.state(), AiDifficulty::Easy, |action| {
            casts(action, id)
        });
        assert!(chance > 0.0, "{why}: {}", spell.0);
    }
}

/// A token is no card: what Polymorph and Indomitable Creativity find is worth more.
#[test]
fn an_own_token_is_given_up_for_a_card() {
    let polymorph = ("Made-up Creativity", "Destroy target artifact or creature. Its controller reveals cards from the top of their library until they reveal a creature card. The player puts that card onto the battlefield and shuffles all other cards revealed this way into their library.");
    for (token, allowed) in [(true, true), (false, false)] {
        let mut creature = None;
        let (mut runner, id) = board(polymorph, |scenario| {
            creature = Some(scenario.add_creature(P0, "Own Ogre", 3, 3).id());
        });
        let creature = creature.expect("made above");
        runner
            .state_mut()
            .objects
            .get_mut(&creature)
            .expect("made above")
            .is_token = token;
        let chance = chance(runner.state(), AiDifficulty::Easy, |action| {
            casts(action, id)
        });
        assert_eq!(chance > 0.0, allowed, "token: {token}, chance {chance}");
    }
}

/// The opponent's Murder is on the stack, aimed at the bot's creature.
#[test]
fn a_creature_is_saved_from_the_opponents_removal() {
    let (mut own, mut other, mut murder) = (None, None, None);
    let (mut runner, disperse) = board(DISPERSE, |scenario| {
        own = Some(scenario.add_creature(P0, "Own Ogre", 3, 3).id());
        other = Some(scenario.add_creature(P0, "Own Squire", 1, 1).id());
        for _ in 0..3 {
            scenario.add_basic_land(P1, ManaColor::Blue);
        }
        murder = Some(
            scenario
                .add_spell_to_hand_from_oracle(P1, MURDER.0, true, MURDER.1)
                .with_mana_cost(blue(2, &[U]))
                .id(),
        );
    });
    let (own, other) = (own.expect("made above"), other.expect("made above"));
    let murder = murder.expect("made above");
    let before = chance(runner.state(), AiDifficulty::Easy, |action| {
        casts(action, disperse)
    });
    assert_eq!(before, 0.0, "nothing threatens it yet");
    runner.act(GameAction::PassPriority).expect("P0 passes");
    runner.cast(murder).target_object(own).commit();
    runner.act(GameAction::PassPriority).expect("P1 passes");
    assert!(
        matches!(
            runner.state().waiting_for,
            WaitingFor::Priority { player: P0 }
        ),
        "reach guard: the bot can respond"
    );
    let after = chance(runner.state(), AiDifficulty::Easy, |action| {
        casts(action, disperse)
    });
    assert!(after > 0.0, "the return saves the creature");
    announce(&mut runner, disperse);
    assert!(offers(runner.state(), |action| aims_at(action, other)));
    for difficulty in DIFFICULTIES {
        let wrong = chance(runner.state(), difficulty, |action| aims_at(action, other));
        assert_eq!(wrong, 0.0, "{difficulty:?} saves the wrong creature");
    }
}

fn aims_at(action: &GameAction, thing: ObjectId) -> bool {
    matches!(action, GameAction::ChooseTarget { target: Some(TargetRef::Object(id)) } if *id == thing)
}

fn announce(runner: &mut GameRunner, spell: ObjectId) {
    let card_id = runner.state().objects[&spell].card_id;
    runner
        .act(GameAction::CastSpell {
            object_id: spell,
            card_id,
            targets: Vec::new(),
            payment_mode: CastPaymentMode::Auto,
        })
        .expect("the spell can be announced");
}

/// The land that Path to Exile gives was added to the harm of the exile, and the sum said
/// that the spell is good for its target.
#[test]
fn with_a_choice_harm_goes_to_the_opponents_creature() {
    for spell in [
        MURDER,
        PATH,
        ("Pongify", "Destroy target creature. It can't be regenerated. Its controller creates a 3/3 green Ape creature token."),
        ("Chaos Warp", "The owner of target permanent shuffles it into their library, then reveals the top card of their library. If it's a permanent card, they put it onto the battlefield."),
    ] {
        let (mut own, mut theirs) = (None, None);
        let (mut runner, id) = board(spell, |scenario| {
            own = Some(scenario.add_creature(P0, "Own Ogre", 3, 3).id());
            theirs = Some(scenario.add_creature(P1, "Their Ogre", 3, 3).id());
        });
        let (own, theirs) = (own.expect("made above"), theirs.expect("made above"));
        announce(&mut runner, id);
        assert!(
            offers(runner.state(), |action| aims_at(action, own)),
            "reach guard: {} asks for its target",
            spell.0
        );
        for difficulty in DIFFICULTIES {
            let own = chance(runner.state(), difficulty, |action| aims_at(action, own));
            assert_eq!(own, 0.0, "{} at {difficulty:?}", spell.0);
        }
        let theirs = chance(runner.state(), AiDifficulty::Easy, |action| {
            aims_at(action, theirs)
        });
        assert!(theirs > 0.5, "{}: {theirs}", spell.0);
    }
}

/// The bot's creature with `oracle` has entered, and its trigger asks or resolves.
fn after_it_entered(
    oracle: &str,
    owner: PlayerId,
    asks: impl Fn(&WaitingFor) -> bool,
) -> (GameRunner, ObjectId) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for _ in 0..6 {
        scenario.add_basic_land(P0, ManaColor::Blue);
    }
    let rock = scenario
        .add_artifact_from_oracle(owner, "Rock", "{T}: Add {C}.")
        .id();
    let creature = scenario
        .add_creature_to_hand_from_oracle(P0, "Made-up Sage", 2, 1, oracle)
        .with_mana_cost(blue(2, &[U]))
        .id();
    let mut runner = scenario.build();
    runner.cast(creature).commit();
    for _ in 0..8 {
        if asks(&runner.state().waiting_for) {
            break;
        }
        runner
            .act(GameAction::PassPriority)
            .expect("priority passes");
    }
    assert!(
        asks(&runner.state().waiting_for),
        "reach guard: {:?}",
        runner.state().waiting_for.variant_name()
    );
    (runner, rock)
}

/// Loran of the Third Path.
#[test]
fn up_to_one_target_is_left_out_when_only_an_own_thing_is_there() {
    let (runner, rock) = after_it_entered(
        "When this creature enters, destroy up to one target artifact or enchantment.",
        P0,
        |waiting| matches!(waiting, WaitingFor::TriggerTargetSelection { .. }),
    );
    for difficulty in DIFFICULTIES {
        let chance = chance(runner.state(), difficulty, |action| aims_at(action, rock));
        assert_eq!(chance, 0.0, "{difficulty:?}");
    }
}

/// Reclamation Sage: the target is forced, saying yes is not.
#[test]
fn you_may_destroy_is_declined_for_an_own_thing_and_accepted_for_theirs() {
    let accepts =
        |action: &GameAction| matches!(action, GameAction::DecideOptionalEffect { accept: true });
    let asks = |waiting: &WaitingFor| matches!(waiting, WaitingFor::OptionalEffectChoice { .. });
    let sage = "When this creature enters, you may destroy target artifact or enchantment.";
    let (runner, _) = after_it_entered(sage, P0, asks);
    for difficulty in DIFFICULTIES {
        assert_eq!(
            chance(runner.state(), difficulty, accepts),
            0.0,
            "{difficulty:?}"
        );
    }
    let (runner, _) = after_it_entered(sage, P1, asks);
    let theirs = chance(runner.state(), AiDifficulty::Easy, accepts);
    assert!(theirs > 0.3, "{theirs}");
}

/// Stifle can only reach the bot's own ability: a draw is let through, a loss may be
/// countered.
#[test]
fn an_own_ability_is_countered_only_when_it_harms_the_bot() {
    let stifle = (
        "Stifle",
        "Counter target activated or triggered ability. (Mana abilities can't be targeted.)",
    );
    for (ability, allowed) in [
        ("{T}: Draw a card.", false),
        ("{T}: You lose 3 life.", true),
    ] {
        let mut source = None;
        let (mut runner, id) = board(stifle, |scenario| {
            source = Some(
                scenario
                    .add_artifact_from_oracle(P0, "Made-up Tome", ability)
                    .id(),
            );
        });
        runner
            .act(GameAction::ActivateAbility {
                source_id: source.expect("made above"),
                ability_index: 0,
                payment_mode: CastPaymentMode::Auto,
            })
            .expect("the ability can be activated");
        assert!(
            offers(runner.state(), |action| casts(action, id)),
            "reach guard: {ability}"
        );
        for difficulty in DIFFICULTIES {
            let chance = chance(runner.state(), difficulty, |action| casts(action, id));
            assert!(
                allowed || chance == 0.0,
                "{ability} at {difficulty:?}: {chance}"
            );
        }
        let easy = chance(runner.state(), AiDifficulty::Easy, |action| {
            casts(action, id)
        });
        assert_eq!(easy > 0.0, allowed, "{ability}: {easy}");
    }
}

/// A modal spell is refused only when each of its modes falls on own things. (`P1` is
/// written out where the opponent has something, so that the second row is no accident.)
#[test]
fn a_modal_spell_needs_one_mode_that_does_something_else() {
    let blast = "Choose one —\n• Counter target blue spell.\n• Destroy target blue permanent.";
    let charm = "Choose one —\n• Destroy target creature.\n• Draw two cards.";
    for (oracle, theirs, allowed) in [
        (blast, false, false),
        (blast, true, true),
        (charm, false, true),
    ] {
        let blue_creature = |scenario: &mut GameScenario, player: PlayerId| {
            scenario
                .add_creature(player, "Blue Ogre", 3, 3)
                .with_mana_cost(blue(1, &[U]));
        };
        let (runner, id) = board(("Made-up Charm", oracle), |scenario| {
            blue_creature(scenario, P0);
            if theirs {
                blue_creature(scenario, P1);
            }
        });
        assert!(
            offers(runner.state(), |action| casts(action, id)),
            "reach guard"
        );
        let chance = chance(runner.state(), AiDifficulty::Easy, |action| {
            casts(action, id)
        });
        assert_eq!(
            chance > 0.0,
            allowed,
            "{oracle} (theirs: {theirs}): {chance}"
        );
    }
}

/// Pacifism. Its harm is no effect of the spell, but what the Aura does where it is.
#[test]
fn a_harmful_aura_is_not_put_on_an_own_creature() {
    for (theirs, allowed) in [(false, false), (true, true)] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        for _ in 0..4 {
            scenario.add_basic_land(P0, ManaColor::Blue);
        }
        own_creature(&mut scenario);
        if theirs {
            scenario.add_creature(P1, "Their Ogre", 3, 3);
        }
        let aura = {
            let mut card = scenario.add_enchantment_to_hand_from_oracle(P0, "Pacifism", "");
            card.with_subtypes(vec!["Aura"])
                .from_oracle_text_with_keywords(
                    &["Enchant"],
                    "Enchant creature\nEnchanted creature can't attack or block.",
                )
                .with_mana_cost(blue(1, &[U]));
            card.id()
        };
        let runner = scenario.build();
        assert!(
            offers(runner.state(), |action| casts(action, aura)),
            "reach guard"
        );
        let chance = chance(runner.state(), AiDifficulty::Easy, |action| {
            casts(action, aura)
        });
        assert_eq!(chance > 0.0, allowed, "theirs: {theirs}, chance {chance}");
    }
}

/// A spell that is allowed for the sake of one own thing is aimed at that one: the token,
/// not the card beside it. The commander is the last to go.
#[test]
fn among_own_things_the_one_that_costs_least_is_chosen() {
    let polymorph = ("Made-up Creativity", "Destroy target artifact or creature. Its controller reveals cards from the top of their library until they reveal a creature card. The player puts that card onto the battlefield and shuffles all other cards revealed this way into their library.");
    let (mut token, mut card, mut commander) = (None, None, None);
    let (mut runner, id) = board(polymorph, |scenario| {
        token = Some(scenario.add_creature(P0, "Own Giant", 8, 8).id());
        card = Some(scenario.add_creature(P0, "Own Ogre", 3, 3).id());
        commander = Some(scenario.add_creature(P0, "Own Leader", 1, 1).id());
    });
    let (token, card) = (token.expect("made above"), card.expect("made above"));
    let commander = commander.expect("made above");
    let objects = &mut runner.state_mut().objects;
    objects.get_mut(&token).expect("made above").is_token = true;
    objects
        .get_mut(&commander)
        .expect("made above")
        .is_commander = true;
    announce(&mut runner, id);
    for difficulty in DIFFICULTIES {
        for wrong in [card, commander] {
            assert!(offers(runner.state(), |action| aims_at(action, wrong)));
            let chance = chance(runner.state(), difficulty, |action| aims_at(action, wrong));
            assert_eq!(chance, 0.0, "{difficulty:?}");
        }
    }
    let token_gone = runner.state_mut().objects.get_mut(&token);
    token_gone.expect("made above").is_token = false;
    for difficulty in DIFFICULTIES {
        let wrong = chance(runner.state(), difficulty, |action| {
            aims_at(action, commander)
        });
        assert_eq!(wrong, 0.0, "{difficulty:?}: the commander before a card");
    }
}

/// "Up to one ... you control": that is the point of the card, so no target isn't better.
#[test]
fn up_to_one_target_you_control_is_still_chosen() {
    let (runner, rock) = after_it_entered(
        "When this creature enters, return up to one other target nonland permanent you control to its owner's hand.",
        P0,
        |waiting| matches!(waiting, WaitingFor::TriggerTargetSelection { .. }),
    );
    let chance = chance(runner.state(), AiDifficulty::Easy, |action| {
        aims_at(action, rock)
    });
    assert!(chance > 0.1, "{chance}");
}

/// Tear Asunder without an artifact in play can only be cast kicked, at the own creature.
#[test]
fn a_kicked_spell_is_judged_by_what_it_does_kicked() {
    for (theirs, allowed) in [(false, false), (true, true)] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        for _ in 0..6 {
            scenario.add_basic_land(P0, ManaColor::Blue);
        }
        own_creature(&mut scenario);
        if theirs {
            scenario.add_creature(P1, "Their Ogre", 3, 3);
        }
        let tear = {
            let mut card = scenario.add_spell_to_hand_from_oracle(P0, "Tear Asunder", true, "");
            card.from_oracle_text_with_keywords(&["Kicker"], "Kicker {1}{U}\nExile target artifact or enchantment. If this spell was kicked, instead exile target nonland permanent.")
                .with_mana_cost(blue(1, &[U]));
            card.id()
        };
        let runner = scenario.build();
        assert!(
            offers(runner.state(), |action| casts(action, tear)),
            "reach guard"
        );
        let chance = chance(runner.state(), AiDifficulty::Easy, |action| {
            casts(action, tear)
        });
        assert_eq!(chance > 0.0, allowed, "theirs: {theirs}, chance {chance}");
    }
}

/// Murderous Rider // Swift End ("Destroy target creature or planeswalker. You lose 2 life.")
/// is announced through the
/// card, and the face is chosen after that.
#[test]
fn an_adventure_is_not_sent_at_own_things() {
    let db = shared_integration_card_db();
    for (theirs, allowed) in [(false, false), (true, true)] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        for _ in 0..4 {
            scenario.add_basic_land(P0, ManaColor::Black);
        }
        own_creature(&mut scenario);
        if theirs {
            scenario.add_creature(P1, "Their Ogre", 3, 3);
        }
        let rider = scenario.add_real_card(P0, "Murderous Rider", Zone::Hand, db);
        let mut runner = scenario.build();
        assert!(
            chance(runner.state(), AiDifficulty::Easy, |action| casts(
                action, rider
            )) > 0.0,
            "the creature can be cast"
        );
        announce(&mut runner, rider);
        let swift_end = |action: &GameAction| {
            matches!(action, GameAction::ChooseAdventureFace { creature: false })
        };
        assert!(offers(runner.state(), swift_end), "reach guard");
        for difficulty in DIFFICULTIES {
            let chance = chance(runner.state(), difficulty, swift_end);
            assert!(allowed || chance == 0.0, "{difficulty:?}: {chance}");
        }
        let easy = chance(runner.state(), AiDifficulty::Easy, swift_end);
        assert_eq!(easy > 0.0, allowed, "theirs: {theirs}, chance {easy}");
    }
}

/// Cards in the own graveyard cost nothing in play: The Scarab God makes a token of one, and
/// Scavenging Ooze grows. An exile for nothing is still refused.
#[test]
fn own_graveyard_cards_are_spent_for_anything_in_return() {
    for (ability, allowed) in [
        ("{0}: Exile target creature card from a graveyard. Create a token that's a copy of it, except it's a 4/4 black Zombie.", true),
        ("{0}: Exile target card from a graveyard. If it was a creature card, put a +1/+1 counter on this creature.", true),
        ("{0}: Exile target instant or sorcery card from a graveyard. Each opponent loses 2 life.", true),
        ("{0}: Exile target card from a graveyard.", false),
    ] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        scenario.add_creature_to_graveyard(P0, "Dead Ogre", 3, 3);
        scenario.add_spell_to_graveyard(P0, "Spent Bolt", true);
        let source = scenario
            .add_creature_from_oracle(P0, "Made-up God", 5, 5, ability)
            .id();
        let runner = scenario.build();
        let activates = |action: &GameAction| {
            matches!(action, GameAction::ActivateAbility { source_id, .. } if *source_id == source)
        };
        assert!(offers(runner.state(), activates), "reach guard: {ability}");
        let chance = chance(runner.state(), AiDifficulty::Easy, activates);
        assert_eq!(chance > 0.0, allowed, "{ability}: {chance}");
    }
}

/// One damage to each creature takes nothing from a board of big own creatures.
#[test]
fn a_sweep_that_everything_survives_costs_nothing() {
    for (toughness, allowed) in [(3, true), (1, false)] {
        let (runner, id) = board(
            (
                "Made-up Ash",
                "Made-up Ash deals 1 damage to each creature.",
            ),
            |scenario| {
                scenario.add_creature(P0, "Own Ogre", 3, toughness);
            },
        );
        let chance = chance(runner.state(), AiDifficulty::Easy, |action| {
            casts(action, id)
        });
        assert_eq!(chance > 0.0, allowed, "toughness {toughness}: {chance}");
    }
}

/// Cascade finds a spell that could only return an own thing: it is not cast for nothing.
#[test]
fn a_free_spell_is_declined_when_only_own_things_can_be_hit() {
    for (theirs, allowed) in [(false, false), (true, true)] {
        let (mut runner, spell) = board(DISPERSE, |scenario| {
            own_artifact(scenario);
            if theirs {
                scenario.add_creature(P1, "Their Ogre", 3, 3);
            }
        });
        runner.state_mut().waiting_for = WaitingFor::CastOffer {
            player: P0,
            kind: CastOfferKind::Cascade {
                hit_card: spell,
                exiled_misses: Vec::new(),
                source_mv: 5,
                source_id: spell,
            },
        };
        let casts = |action: &GameAction| {
            matches!(
                action,
                GameAction::CascadeChoice {
                    choice: CastChoice::Cast
                }
            )
        };
        assert!(offers(runner.state(), casts), "reach guard");
        let config = config(AiDifficulty::Easy);
        let score = score_candidates(runner.state(), P0, &config)
            .into_iter()
            .find(|(action, _)| casts(action))
            .map(|(_, score)| score);
        assert_eq!(
            score.is_some_and(f64::is_finite),
            allowed,
            "theirs: {theirs}, score {score:?}"
        );
    }
}

/// Three small own creatures: a token, one that draws a card when it enters, the commander.
fn token_card_and_commander(spell: (&str, &str)) -> (GameRunner, ObjectId, [ObjectId; 3]) {
    let mut own = Vec::new();
    let (mut runner, id) = board(spell, |scenario| {
        own.push(scenario.add_creature(P0, "Own Token", 1, 1).id());
        own.push(
            scenario
                .add_creature_from_oracle(
                    P0,
                    "Elvish Visionary",
                    1,
                    1,
                    "When this creature enters, draw a card.",
                )
                .id(),
        );
        own.push(scenario.add_creature(P0, "Own Leader", 1, 1).id());
    });
    let own: [ObjectId; 3] = own.try_into().expect("three made above");
    let objects = &mut runner.state_mut().objects;
    objects.get_mut(&own[0]).expect("made above").is_token = true;
    objects.get_mut(&own[2]).expect("made above").is_commander = true;
    (runner, id, own)
}

/// Ephemerate and Otherworldly Journey exile a creature and bring it back, so nothing is
/// lost: the creature that triggers and the commander stay as good targets as the token.
#[test]
fn a_flicker_can_take_a_creature_and_the_commander_beside_a_token() {
    for spell in [
        (
            "Ephemerate",
            "Exile target creature you control, then return it to the battlefield under its owner's control.",
        ),
        (
            "Otherworldly Journey",
            "Exile target creature. At the beginning of the next end step, return that card to the battlefield under its owner's control with a +1/+1 counter on it.",
        ),
    ] {
        let (mut runner, id, [_, creature, commander]) = token_card_and_commander(spell);
        announce(&mut runner, id);
        for (who, target) in [("the creature", creature), ("the commander", commander)] {
            let chance = chance(runner.state(), AiDifficulty::Easy, |action| {
                aims_at(action, target)
            });
            assert!(chance > 0.05, "{} at {who}: {chance}", spell.0);
        }
    }
}

/// Finale of Eternity and Indomitable Creativity put other cards onto the battlefield than
/// the one they destroy: that is no flicker.
#[test]
fn a_spell_that_brings_other_cards_back_is_aimed_at_the_opponent() {
    let (mut own, mut theirs) = (None, None);
    let (mut runner, id) = board(
        (
            "Made-up Finale",
            "Destroy target creature. Return all creature cards from your graveyard to the battlefield.",
        ),
        |scenario| {
            own = Some(scenario.add_creature(P0, "Own Ogre", 3, 3).id());
            theirs = Some(scenario.add_creature(P1, "Their Ogre", 3, 3).id());
        },
    );
    let (own, theirs) = (own.expect("made above"), theirs.expect("made above"));
    announce(&mut runner, id);
    assert!(offers(runner.state(), |action| aims_at(action, own)));
    for difficulty in DIFFICULTIES {
        let own = chance(runner.state(), difficulty, |action| aims_at(action, own));
        assert_eq!(own, 0.0, "{difficulty:?}");
    }
    let theirs = chance(runner.state(), AiDifficulty::Easy, |action| {
        aims_at(action, theirs)
    });
    assert!(theirs > 0.5, "{theirs}");
}

/// A returned token is gone, a returned card is only paid for again.
#[test]
fn a_token_is_no_better_than_a_card_to_return() {
    let rescue = (
        "Made-up Rescue",
        "Return target nonland permanent you control to its owner's hand.",
    );
    let (mut token, mut rock) = (None, None);
    let (mut runner, id) = board(rescue, |scenario| {
        token = Some(scenario.add_creature(P0, "Own Token", 1, 1).id());
        rock = Some(
            scenario
                .add_artifact_from_oracle(P0, "Own Rock", "{T}: Add {C}.")
                .id(),
        );
    });
    let (token, rock) = (token.expect("made above"), rock.expect("made above"));
    let token = runner.state_mut().objects.get_mut(&token);
    token.expect("made above").is_token = true;
    announce(&mut runner, id);
    let chance = chance(runner.state(), AiDifficulty::Easy, |action| {
        aims_at(action, rock)
    });
    assert!(chance > 0.05, "{chance}");
}

// ---- Activated abilities whose text names only own things ----

const COMES_BACK_LATER: &str = "{U}: Exile ~. Return it to the battlefield under its owner's control at the beginning of the next end step.";
const PHASES_OUT: &str = "{U}: ~ phases out.";
const HAVEN: &str = "{U}: Exile target permanent you control.";
const RETURNS_ONE: &str = "{U}: Return target permanent you control to its owner's hand.";

fn activates(action: &GameAction, source: ObjectId) -> bool {
    matches!(action, GameAction::ActivateAbility { source_id, .. } if *source_id == source)
}

/// The bot's main phase with one creature, a 4/5 with that text.
fn shifter(oracle: &str, things: impl FnOnce(&mut GameScenario)) -> (GameRunner, ObjectId) {
    let mut source = None;
    let (runner, _) = board(("Divination", "Draw two cards."), |scenario| {
        source = Some(
            scenario
                .add_creature_from_oracle(P0, "Made-up Shifter", 4, 5, oracle)
                .id(),
        );
        things(scenario);
    });
    (runner, source.expect("made above"))
}

#[test]
fn an_ability_that_only_harms_what_it_names_needs_a_reason() {
    let mut wrong = Vec::new();
    for (oracle, has_a_reason) in [
        (COMES_BACK_LATER, false),
        (PHASES_OUT, false),
        (HAVEN, false),
        (RETURNS_ONE, false),
        ("{U}: This creature's owner shuffles it into their library.", false),
        ("{U}: Destroy target artifact, creature, or land you control.", false),
        ("{U}: Destroy target permanent you own.", false),
        ("{U}: ~ gets +1/-1 until end of turn.", false),
        ("{U}: Tap ~. It gains indestructible until end of turn.", false),
        ("{U}, Sacrifice ~: Destroy up to two target lands.", false),
        ("When ~ enters, draw a card.\n{U}: Exile ~. Return it to the battlefield under its owner's control at the beginning of the next end step.", true),
        ("When ~ enters, draw a card.\n{U}: Return target permanent you control to its owner's hand.", true),
        ("{U}: This creature's owner shuffles it into their library. Draw two cards.", true),
    ] {
        let (runner, source) = shifter(oracle, |_| {});
        assert!(
            offers(runner.state(), |action| activates(action, source)),
            "reach guard: {oracle}"
        );
        for difficulty in DIFFICULTIES {
            let chance = chance(runner.state(), difficulty, |action| {
                activates(action, source)
            });
            if (chance > 0.0) != has_a_reason {
                wrong.push(format!("{difficulty:?} {chance:.3}: {oracle}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn an_ability_takes_an_own_creature_out_of_an_opponents_reach() {
    for oracle in [COMES_BACK_LATER, PHASES_OUT, HAVEN, RETURNS_ONE] {
        let mut murder = None;
        let (mut runner, source) = shifter(oracle, |scenario| {
            for _ in 0..3 {
                scenario.add_basic_land(P1, ManaColor::Blue);
            }
            murder = Some(
                scenario
                    .add_spell_to_hand_from_oracle(P1, MURDER.0, true, MURDER.1)
                    .with_mana_cost(blue(2, &[U]))
                    .id(),
            );
        });
        runner.act(GameAction::PassPriority).expect("P0 passes");
        runner
            .cast(murder.expect("made above"))
            .target_object(source)
            .commit();
        runner.act(GameAction::PassPriority).expect("P1 passes");
        for difficulty in DIFFICULTIES {
            let chance = chance(runner.state(), difficulty, |action| {
                activates(action, source)
            });
            assert!(chance > 0.0, "{difficulty:?}: {oracle}");
        }
    }
}

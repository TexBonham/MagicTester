//! The bot doesn't aim harm at its own spells and permanents without a reason.
//!
//! Found in 260 games of public decks against an opponent who only plays lands: the bot
//! cast 70 counterspells, all at its own spells. The fixtures parse the printed Oracle
//! texts, and every test asks the scored path that the chooser samples from, at every
//! difficulty: a level that samples widely (Easy) takes any candidate that is only a
//! little worse than passing.

use engine::ai_support::candidate_actions;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::{CastPaymentMode, GameState, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost, ManaCostShard};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use rand::rngs::SmallRng;
use rand::SeedableRng;

use crate::config::{create_config, AiConfig, AiDifficulty, Platform};
use crate::search::{choose_action, score_candidates};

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
            why: "it enters again with a trigger",
            spell: DISPERSE,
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
            why: "nothing but the spell is spent, and it draws a card",
            spell: (
                "Made-up Repulse",
                "Return target nonland permanent to its owner's hand.\nDraw a card.",
            ),
            things: own_creature,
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
    let mut own = None;
    let mut murder = None;
    let (mut runner, disperse) = board(DISPERSE, |scenario| {
        own = Some(scenario.add_creature(P0, "Own Ogre", 3, 3).id());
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
    let (own, murder) = (own.expect("made above"), murder.expect("made above"));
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
    their_artifact: bool,
    asks: impl Fn(&WaitingFor) -> bool,
) -> (GameRunner, ObjectId) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for _ in 0..6 {
        scenario.add_basic_land(P0, ManaColor::Blue);
    }
    let rock = scenario
        .add_artifact_from_oracle(P0, "Own Rock", "{T}: Add {C}.")
        .id();
    if their_artifact {
        scenario.add_artifact_from_oracle(P1, "Their Rock", "{T}: Add {C}.");
    }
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
        false,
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
    let (runner, _) = after_it_entered(sage, false, asks);
    for difficulty in DIFFICULTIES {
        assert_eq!(
            chance(runner.state(), difficulty, accepts),
            0.0,
            "{difficulty:?}"
        );
    }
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

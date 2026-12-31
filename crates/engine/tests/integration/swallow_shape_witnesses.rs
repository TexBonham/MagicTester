//! Runtime witnesses for the carriers that the swallowed-clause audit credits by the shape
//! of an effect (`ForEachCarrier` and its neighbours in
//! `crates/phase-parser/src/parser/swallow_check.rs`) and that no other test plays with a
//! printed card: a permission per owner (Suspend Aggression), a reward per won flip whose
//! attacking tokens each ask for their defender (Goblin Traprunner), the grants on the copy
//! of a permanent spell (Nalfeshnee) and "if you do" behind an optional mill (Barrowgoyf).
//! The texts are the MTGJSON texts of the printed cards.

use engine::game::combat::AttackTarget;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::events::GameEvent;
use engine::types::game_state::{GameRng, RandomDraw, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;
use rand::Rng;

const P2: PlayerId = PlayerId(2);

const SUSPEND_AGGRESSION: &str = "Exile target nonland permanent and the top card of your library. For each of those cards, its owner may play it until the end of their next turn.";
const GOBLIN_TRAPRUNNER: &str = "Whenever this creature attacks, flip three coins. For each flip you win, create a 1/1 red Goblin creature token that's tapped and attacking.";
const NALFESHNEE: &str = "Flying\nWhenever you cast a spell from exile, copy it. You may choose new targets for the copy. If it's a permanent spell, the copy gains haste and \"At the beginning of the end step, sacrifice this permanent.\" (A copy of a permanent spell becomes a token.)";
const BARROWGOYF: &str = "Deathtouch, lifelink\nBarrowgoyf's power is equal to the number of card types among cards in all graveyards and its toughness is equal to that number plus 1.\nWhenever this creature deals combat damage to a player, you may mill that many cards. If you do, you may put a creature card from among them into your hand.";

/// Passes priority with empty attack and block declarations until `done`; `answer` answers
/// every other prompt.
fn pass_until(
    runner: &mut GameRunner,
    mut answer: impl FnMut(&WaitingFor) -> GameAction,
    done: impl Fn(&GameRunner) -> bool,
) -> Vec<GameEvent> {
    let mut events = Vec::new();
    for _ in 0..200 {
        if done(runner) {
            return events;
        }
        let action = match runner.state().waiting_for.clone() {
            WaitingFor::Priority { .. } => {
                events.extend(runner.pass_holding_team().expect("priority passes"));
                continue;
            }
            WaitingFor::DeclareAttackers { .. } => GameAction::DeclareAttackers {
                attacks: vec![],
                bands: vec![],
            },
            WaitingFor::DeclareBlockers { .. } => GameAction::DeclareBlockers {
                assignments: vec![],
            },
            prompt => answer(&prompt),
        };
        events.extend(
            runner
                .act(action.clone())
                .unwrap_or_else(|error| panic!("{action:?}: {error:?}"))
                .events,
        );
    }
    panic!("the awaited moment did not come");
}

fn no_prompt(prompt: &WaitingFor) -> GameAction {
    panic!("unexpected prompt {prompt:?}")
}

fn stack_is_empty(runner: &GameRunner) -> bool {
    runner.state().stack.is_empty()
        && matches!(runner.state().waiting_for, WaitingFor::Priority { .. })
}

fn main_phase(players: u8) -> GameScenario {
    let mut scenario = GameScenario::new_n_player(players, 42);
    scenario.at_phase(Phase::PreCombatMain);
    for seat in 0..players {
        scenario.with_library_top(
            PlayerId(seat),
            &["Filler One", "Filler Two", "Filler Three", "Filler Four"],
        );
    }
    scenario
}

fn zone(runner: &GameRunner, id: ObjectId) -> Zone {
    runner.state().objects[&id].zone
}

fn may_cast(runner: &GameRunner, id: ObjectId) -> bool {
    engine::ai_support::legal_actions(runner.state())
        .iter()
        .any(|action| matches!(action, GameAction::CastSpell { object_id, .. } if *object_id == id))
}

/// Each owner may cast the own card, and nobody the other's, until the end of the owner's
/// next turn: P1 through P1's next turn, P0 through P0's.
#[test]
fn suspend_aggression_lets_each_owner_play_the_own_card_through_the_own_next_turn() {
    let mut scenario = main_phase(2);
    let theirs = scenario
        .add_creature(P1, "Grizzly Bears", 2, 2)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mine = scenario
        .add_creature_to_library_top(P0, "Runeclaw Bear", 2, 2)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Suspend Aggression", true, SUSPEND_AGGRESSION)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();
    runner.cast(spell).target_object(theirs).resolve();
    assert_eq!(zone(&runner, theirs), Zone::Exile, "reach");
    assert_eq!(zone(&runner, mine), Zone::Exile, "reach");

    let first = runner.state().turn_number;
    // (turn after the spell, whose turn, whose card may be cast)
    for (later, active, castable) in [
        (0, P0, Some(mine)),
        (1, P1, Some(theirs)),
        (2, P0, Some(mine)),
        (3, P1, None),
        (4, P0, None),
    ] {
        pass_until(&mut runner, no_prompt, |r| {
            r.state().turn_number == first + later
                && r.state().phase == Phase::PreCombatMain
                && stack_is_empty(r)
        });
        assert_eq!(runner.state().active_player, active, "reach");
        for card in [mine, theirs] {
            assert_eq!(
                may_cast(&runner, card),
                castable == Some(card),
                "{later} turns later, {}",
                runner.state().objects[&card].name
            );
        }
    }
}

/// Three opponents' worth of defenders: each Goblin asks which player it attacks, and all
/// won flips are paid.
#[test]
fn goblin_traprunners_tokens_each_choose_a_defender() {
    let mut scenario = main_phase(3);
    let runner_goblin = scenario
        .add_creature_from_oracle(P0, "Goblin Traprunner", 4, 2, GOBLIN_TRAPRUNNER)
        .id();
    let mut runner = scenario.build();
    pass_attack(&mut runner, runner_goblin);
    // The first seed whose three coins hold two wins.
    let seed = (0u64..64)
        .find(|seed| {
            let mut trial = GameRng::seed_from_u64(*seed);
            (0..3)
                .filter(|_| trial.draw(RandomDraw::Outcome).random_bool(0.5))
                .count()
                == 2
        })
        .expect("a seed with two wins");
    runner.state_mut().rng_seed = seed;
    runner.state_mut().rng = GameRng::seed_from_u64(seed);

    let mut asked = 0;
    let events = pass_until(
        &mut runner,
        |prompt| match prompt {
            WaitingFor::EntryAttackTargetChoice { valid_targets, .. } => {
                assert_eq!(valid_targets.len(), 2, "either opponent");
                asked += 1;
                GameAction::ChooseEntryAttackTarget {
                    target: AttackTarget::Player(if asked == 1 { P1 } else { P2 }),
                }
            }
            other => panic!("unexpected prompt {other:?}"),
        },
        stack_is_empty,
    );
    let wins = events
        .iter()
        .filter(|event| matches!(event, GameEvent::CoinFlipped { won: true, .. }))
        .count();
    let combat = runner.state().combat.as_ref().expect("still in combat");
    let mut defenders: Vec<PlayerId> = combat
        .attackers
        .iter()
        .filter(|attacker| attacker.object_id != runner_goblin)
        .map(|attacker| {
            assert!(runner.state().objects[&attacker.object_id].tapped);
            attacker.defending_player
        })
        .collect();
    defenders.sort();
    assert_eq!(wins, 2, "reach");
    assert_eq!(asked, 2, "one question per token");
    assert_eq!(defenders, [P1, P2]);
}

/// Declares `attacker` on P1 in the coming combat and leaves its trigger on the stack.
fn pass_attack(runner: &mut GameRunner, attacker: ObjectId) {
    pass_until_attackers(runner);
    runner
        .declare_attackers(&[(attacker, AttackTarget::Player(P1))])
        .expect("the attack");
}

fn pass_until_attackers(runner: &mut GameRunner) {
    for _ in 0..20 {
        if matches!(
            runner.state().waiting_for,
            WaitingFor::DeclareAttackers { .. }
        ) {
            return;
        }
        runner.pass_holding_team().expect("priority passes");
    }
    panic!("no attack declaration came");
}

/// The copy of a creature spell cast from exile has haste and one sacrifice trigger; the
/// original creature keeps neither.
#[test]
fn nalfeshnees_copy_has_haste_and_goes_with_one_trigger() {
    let mut scenario = main_phase(2);
    scenario.add_creature_from_oracle(P0, "Nalfeshnee", 4, 6, NALFESHNEE);
    let bear = scenario
        .add_creature_to_library_top(P0, "Grizzly Bears", 2, 2)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let impulse = scenario
        .add_spell_to_hand_from_oracle(
            P0,
            "Impulse",
            false,
            "Exile the top card of your library. You may play that card this turn.",
        )
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();
    runner.cast(impulse).resolve();
    assert_eq!(zone(&runner, bear), Zone::Exile, "reach");
    runner.cast(bear).commit();
    pass_until(&mut runner, no_prompt, stack_is_empty);
    let copy = runner
        .state()
        .battlefield
        .iter()
        .copied()
        .find(|id| runner.state().objects[id].is_token)
        .expect("the copy became a token");
    assert!(runner.state().objects[&copy].has_keyword(&Keyword::Haste));
    assert!(!runner.state().objects[&bear].has_keyword(&Keyword::Haste));

    pass_until(&mut runner, no_prompt, |r| r.state().phase == Phase::End);
    assert_eq!(runner.state().stack.len(), 1, "one trigger, not two");
    pass_until(&mut runner, no_prompt, stack_is_empty);
    assert!(!runner.state().battlefield.contains(&copy));
    assert_eq!(zone(&runner, bear), Zone::Battlefield);
}

/// "If you do": a declined mill leaves nothing to choose from, also with a creature card
/// already in the graveyard; an accepted one offers only the milled creature cards.
#[test]
fn barrowgoyf_offers_a_milled_creature_only_after_the_mill() {
    for accept in [true, false] {
        let mut scenario = main_phase(2);
        let old = scenario
            .add_creature_to_graveyard(P0, "Old Bears", 2, 2)
            .id();
        let milled = scenario
            .add_creature_to_library_top(P0, "Grizzly Bears", 2, 2)
            .id();
        let goyf = scenario
            .add_creature_from_oracle(P0, "Barrowgoyf", 0, 1, BARROWGOYF)
            .id();
        let mut runner = scenario.build();
        pass_until_attackers(&mut runner);
        assert_eq!(
            runner.state().objects[&goyf].power(Reader::Outside),
            Some(1),
            "reach: one card type"
        );
        runner
            .declare_attackers(&[(goyf, AttackTarget::Player(P1))])
            .expect("the attack");
        let mut offered = Vec::new();
        pass_until(
            &mut runner,
            |prompt| match prompt {
                WaitingFor::OptionalEffectChoice { .. } => {
                    GameAction::DecideOptionalEffect { accept }
                }
                WaitingFor::EffectZoneChoice { cards, .. } => {
                    offered = cards.to_vec();
                    GameAction::SelectCards {
                        cards: vec![milled],
                    }
                }
                other => panic!("unexpected prompt {other:?}"),
            },
            |r| r.state().phase == Phase::PostCombatMain,
        );
        assert_eq!(runner.life(P1), 19, "reach");
        assert_eq!(zone(&runner, old), Zone::Graveyard);
        if accept {
            assert_eq!(offered, [milled]);
            assert_eq!(zone(&runner, milled), Zone::Hand);
        } else {
            assert_eq!(offered, []);
            assert_eq!(zone(&runner, milled), Zone::Library);
        }
    }
}

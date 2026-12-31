//! CR 608.2g: "Its controller … exiles cards from the top of their library until they exile a
//! nonland card …. They may cast that card without paying its mana cost." The player whose spell
//! was countered (or whose permanent was destroyed) does all of it: mills, exiles, and casts the
//! card for free while the spell resolves. What isn't cast goes to the bottom afterwards.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const TIBALTS_TRICKERY: &str = "Counter target spell. Choose 1, 2, or 3 at random. Its controller mills that many cards, then exiles cards from the top of their library until they exile a nonland card with a different name than that spell. They may cast that card without paying its mana cost. Then they put the exiled cards on the bottom of their library in a random order.";
const TRANSFORMING_FLOURISH: &str = "Demonstrate (When you cast this spell, you may copy it. If you do, choose an opponent to also copy it. Players may choose new targets for their copies.)\nDestroy target artifact or creature you don't control. If that permanent is destroyed this way, its controller exiles cards from the top of their library until they exile a nonland card, then they may cast that card without paying its mana cost.";
const SHOCK: &str = "Shock deals 2 damage to any target.";

/// Passes priority until the player who lost the spell or permanent is offered the free cast.
/// The caster's own copy ("demonstrate") is declined on the way.
fn to_the_offer(runner: &mut GameRunner, caster: engine::types::player::PlayerId) {
    for _ in 0..24 {
        match runner.state().waiting_for.clone() {
            WaitingFor::OptionalEffectChoice { player, .. } if player == caster => {
                runner
                    .act(GameAction::DecideOptionalEffect { accept: false })
                    .unwrap();
            }
            WaitingFor::OptionalEffectChoice { .. } => return,
            WaitingFor::Priority { .. } => {
                assert!(!runner.state().stack.is_empty(), "nothing was offered");
                runner.act(GameAction::PassPriority).unwrap();
            }
            other => panic!("unexpected prompt {other:?}"),
        }
    }
    panic!("nothing was offered");
}

fn zone(runner: &GameRunner, id: ObjectId) -> Zone {
    runner.state().objects[&id].zone
}

struct Trickery {
    runner: GameRunner,
    countered: ObjectId,
    lands: [ObjectId; 4],
    same_name: ObjectId,
    hit: ObjectId,
    below: ObjectId,
}

/// P0's "Grizzly Bears" is countered by P1. P0's library: four lands (one to three are milled),
/// another "Grizzly Bears", "Hill Giant", and a last card nobody reaches.
fn trickery() -> Trickery {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let below = scenario
        .add_creature_to_library_top(P0, "Runeclaw Bear", 2, 2)
        .id();
    let hit = scenario
        .add_creature_to_library_top(P0, "Hill Giant", 3, 3)
        .with_mana_cost(ManaCost::generic(4))
        .id();
    let same_name = scenario
        .add_creature_to_library_top(P0, "Grizzly Bears", 2, 2)
        .with_mana_cost(ManaCost::generic(2))
        .id();
    let lands = [(); 4].map(|()| scenario.add_land_to_library_top(P0, "Forest").id());
    let countered = scenario
        .add_creature_to_hand_from_oracle(P0, "Grizzly Bears", 2, 2, "")
        .with_mana_cost(ManaCost::zero())
        .id();
    let spell = scenario
        .add_spell_to_hand_from_oracle(P1, "Tibalt's Trickery", true, TIBALTS_TRICKERY)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    runner.cast(countered).commit();
    runner.act(GameAction::PassPriority).unwrap();
    runner.cast(spell).target_object(countered).commit();
    to_the_offer(&mut runner, P1);
    Trickery {
        runner,
        countered,
        lands,
        same_name,
        hit,
        below,
    }
}

#[test]
fn the_countered_player_mills_exiles_and_is_offered_the_card() {
    let t = trickery();
    assert!(
        matches!(
            t.runner.state().waiting_for,
            WaitingFor::OptionalEffectChoice { player: P0, .. }
        ),
        "{:?}",
        t.runner.state().waiting_for
    );
    assert_eq!(zone(&t.runner, t.countered), Zone::Graveyard);
    let milled = t
        .lands
        .iter()
        .filter(|id| zone(&t.runner, **id) == Zone::Graveyard)
        .count();
    assert!((1..=3).contains(&milled), "{milled} milled");
    let exiled = t
        .lands
        .iter()
        .filter(|id| zone(&t.runner, **id) == Zone::Exile)
        .count();
    assert_eq!(milled + exiled, 4);
    assert_eq!(
        zone(&t.runner, t.same_name),
        Zone::Exile,
        "a card with the countered spell's name doesn't end the search"
    );
    assert_eq!(zone(&t.runner, t.hit), Zone::Exile);
    assert_eq!(zone(&t.runner, t.below), Zone::Library);
}

#[test]
fn the_free_cast_is_made_as_the_spell_resolves() {
    let mut t = trickery();
    t.runner
        .act(GameAction::DecideOptionalEffect { accept: true })
        .unwrap();
    assert_eq!(zone(&t.runner, t.hit), Zone::Stack);
    assert_eq!(t.runner.state().objects[&t.hit].controller, P0);
    assert_eq!(zone(&t.runner, t.same_name), Zone::Library);
    assert_eq!(t.runner.state().players[0].library[0], t.below);
    assert!(!t.lands.iter().any(|id| zone(&t.runner, *id) == Zone::Exile));
    t.runner.advance_until_stack_empty();
    assert_eq!(zone(&t.runner, t.hit), Zone::Battlefield);
}

#[test]
fn a_declined_card_goes_to_the_bottom_with_the_others() {
    let mut t = trickery();
    t.runner
        .act(GameAction::DecideOptionalEffect { accept: false })
        .unwrap();
    assert_eq!(zone(&t.runner, t.hit), Zone::Library);
    assert_eq!(zone(&t.runner, t.same_name), Zone::Library);
    assert_eq!(t.runner.state().players[0].library[0], t.below);
    assert!(t.runner.state().stack.is_empty());
}

/// P0 destroys P1's creature; P1's library has a land and then `Shock` or a creature.
#[test]
fn the_destroyed_permanents_controller_casts_for_free() {
    for instant in [true, false] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let victim = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
        let hit = if instant {
            scenario
                .add_spell_to_library_top(P1, "Shock", true)
                .from_oracle_text(SHOCK)
                .with_mana_cost(ManaCost::generic(1))
                .id()
        } else {
            scenario
                .add_creature_to_library_top(P1, "Grizzly Bears", 2, 2)
                .with_mana_cost(ManaCost::generic(2))
                .id()
        };
        let miss = scenario.add_land_to_library_top(P1, "Island").id();
        let spell = scenario
            .add_spell_to_hand_from_oracle(P0, "Transforming Flourish", true, TRANSFORMING_FLOURISH)
            .with_mana_cost(ManaCost::zero())
            .id();
        let mut runner = scenario.build();
        runner.cast(spell).target_object(victim).commit();
        to_the_offer(&mut runner, P0);
        assert_eq!(zone(&runner, victim), Zone::Graveyard);
        assert_eq!([miss, hit].map(|id| zone(&runner, id)), [Zone::Exile; 2]);
        runner
            .act(GameAction::DecideOptionalEffect { accept: true })
            .unwrap();
        if instant {
            assert!(
                matches!(
                    runner.state().waiting_for,
                    WaitingFor::TargetSelection { player: P1, .. }
                ),
                "{:?}",
                runner.state().waiting_for
            );
            runner
                .act(GameAction::ChooseTarget {
                    target: Some(TargetRef::Player(P0)),
                })
                .unwrap();
        }
        assert_eq!(zone(&runner, hit), Zone::Stack);
        assert_eq!(runner.state().objects[&hit].controller, P1);
        runner.advance_until_stack_empty();
        assert_eq!(runner.life(P0), if instant { 18 } else { 20 });
        assert_eq!(zone(&runner, miss), Zone::Exile, "nothing moves the misses");
    }
}

#[test]
fn a_permanent_that_survives_gives_nothing() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let victim = scenario
        .add_creature(P1, "Darksteel Myr", 0, 1)
        .indestructible()
        .id();
    let top = scenario
        .add_creature_to_library_top(P1, "Grizzly Bears", 2, 2)
        .id();
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Transforming Flourish", true, TRANSFORMING_FLOURISH)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    runner.cast(spell).target_object(victim).commit();
    for _ in 0..24 {
        match runner.state().waiting_for.clone() {
            WaitingFor::OptionalEffectChoice { player: P0, .. } => {
                runner
                    .act(GameAction::DecideOptionalEffect { accept: false })
                    .unwrap();
            }
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => break,
            WaitingFor::Priority { .. } => {
                runner.act(GameAction::PassPriority).unwrap();
            }
            other => panic!("unexpected prompt {other:?}"),
        }
    }
    assert_eq!(zone(&runner, victim), Zone::Battlefield);
    assert_eq!(zone(&runner, top), Zone::Library);
}

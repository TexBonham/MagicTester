//! "An opponent controls N or more <things>" asks for one opponent who controls that many. At
//! a table of four, the things of several opponents are not added up (Tectonic Edge, Defense
//! of the Heart, Razorlash Transmogrant, Walking Dream).

use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::types::actions::GameAction;
use engine::types::game_state::CastPaymentMode;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;
use engine::types::PlayerId;

const TECTONIC_EDGE: &str = "{T}: Add {C}.\n{1}, {T}, Sacrifice this land: Destroy target nonbasic land. Activate only if an opponent controls four or more lands.";
const DEFENSE_OF_THE_HEART: &str = "At the beginning of your upkeep, if an opponent controls three or more creatures, sacrifice this enchantment, search your library for up to two creature cards, put those cards onto the battlefield, then shuffle.";
const RAZORLASH_TRANSMOGRANT: &str = "This creature can't block.\n{4}{B}{B}: Return this card from your graveyard to the battlefield with a +1/+1 counter on it. This ability costs {4} less to activate if an opponent controls four or more nonbasic lands.";
const WALKING_DREAM: &str = "This creature can't be blocked.\nThis creature doesn't untap during your untap step if an opponent controls two or more creatures.";

/// How many of the things each of the three opponents controls.
type PerOpponent = [usize; 3];

fn opponents(counts: PerOpponent) -> impl Iterator<Item = (PlayerId, usize)> {
    counts
        .into_iter()
        .enumerate()
        .map(|(index, count)| (PlayerId(index as u8 + 1), count))
}

fn give_lands(scenario: &mut GameScenario, counts: PerOpponent) -> Vec<ObjectId> {
    opponents(counts)
        .flat_map(|(player, count)| (0..count).map(move |_| player))
        .map(|player| scenario.add_land(player, "Nonbasic Land").id())
        .collect()
}

fn give_creatures(scenario: &mut GameScenario, counts: PerOpponent) {
    for (player, count) in opponents(counts) {
        for _ in 0..count {
            scenario.add_creature(player, "Grizzly Bears", 2, 2);
        }
    }
}

fn mana(scenario: &mut GameScenario, color: ManaType, count: usize) {
    let units = (0..count)
        .map(|_| ManaUnit::new(color, ObjectId(0), false, vec![]))
        .collect();
    scenario.with_mana_pool(P0, units);
}

/// Whether the engine accepts the activation, asked on a copy of the game.
fn can_activate(runner: &GameRunner, source_id: ObjectId, ability_index: usize) -> bool {
    GameRunner::from_state(runner.state().clone())
        .act(GameAction::ActivateAbility {
            source_id,
            ability_index,
            payment_mode: CastPaymentMode::Auto,
        })
        .is_ok()
}

fn tectonic_edge_works(lands: PerOpponent) -> bool {
    let mut scenario = GameScenario::new_n_player(4, 42);
    scenario.at_phase(Phase::PreCombatMain);
    let edge = scenario
        .add_land_from_oracle(P0, "Tectonic Edge", TECTONIC_EDGE)
        .id();
    let target = give_lands(&mut scenario, lands)[0];
    mana(&mut scenario, ManaType::Colorless, 1);
    let mut runner = scenario.build();
    let works = can_activate(&runner, edge, 1);
    if works {
        runner
            .activate(edge, 1)
            .target_object(target)
            .resolve()
            .assert_zone(&[target, edge], Zone::Graveyard);
    }
    works
}

#[test]
fn tectonic_edge_needs_four_lands_with_one_opponent() {
    assert!(tectonic_edge_works([4, 1, 1]));
    assert!(tectonic_edge_works([1, 0, 5]));
    assert!(!tectonic_edge_works([2, 2, 2]), "six lands, but two each");
    assert!(!tectonic_edge_works([3, 3, 3]));
}

/// Returns whether the upkeep trigger of Defense of the Heart fired and sacrificed it.
fn defense_of_the_heart_fires(creatures: PerOpponent) -> bool {
    let mut scenario = GameScenario::new_n_player(4, 42);
    scenario.at_phase(Phase::Untap);
    scenario.with_library_top(P0, &["Forest", "Forest"]);
    let defense = scenario
        .add_enchantment_from_oracle(P0, "Defense of the Heart", DEFENSE_OF_THE_HEART)
        .id();
    give_creatures(&mut scenario, creatures);
    let mut runner = scenario.build();
    runner.advance_to_upkeep();
    let fired = !runner.state().stack.is_empty();
    runner.advance_until_stack_empty();
    let sacrificed = runner.state().objects[&defense].zone == Zone::Graveyard;
    assert_eq!(fired, sacrificed, "what triggered here also resolves");
    fired
}

#[test]
fn defense_of_the_heart_needs_three_creatures_with_one_opponent() {
    assert!(defense_of_the_heart_fires([0, 3, 0]));
    assert!(!defense_of_the_heart_fires([1, 1, 1]), "one creature each");
    assert!(!defense_of_the_heart_fires([2, 2, 2]));
}

/// CR 601.2f: with {B}{B} alone, Razorlash Transmogrant's ability can be paid for only when it
/// costs {4} less.
fn razorlash_transmogrant_is_cheap(lands: PerOpponent) -> bool {
    let mut scenario = GameScenario::new_n_player(4, 42);
    scenario.at_phase(Phase::PreCombatMain);
    let mut card = scenario.add_creature_to_graveyard(P0, "Razorlash Transmogrant", 3, 1);
    let zombie = card
        .as_artifact_creature()
        .from_oracle_text(RAZORLASH_TRANSMOGRANT)
        .id();
    give_lands(&mut scenario, lands);
    mana(&mut scenario, ManaType::Black, 2);
    let mut runner = scenario.build();
    let cheap = can_activate(&runner, zombie, 0);
    if cheap {
        runner
            .activate(zombie, 0)
            .resolve()
            .assert_zone(&[zombie], Zone::Battlefield);
    }
    cheap
}

#[test]
fn razorlash_transmogrant_needs_four_nonbasic_lands_with_one_opponent() {
    assert!(razorlash_transmogrant_is_cheap([0, 0, 4]));
    assert!(
        !razorlash_transmogrant_is_cheap([2, 2, 2]),
        "six lands, two each"
    );
}

/// Whether a tapped Walking Dream is still tapped after its controller's untap step.
fn walking_dream_stays_tapped(creatures: PerOpponent) -> bool {
    let mut scenario = GameScenario::new_n_player(4, 42);
    scenario.at_phase(Phase::Untap);
    scenario.with_library_top(P0, &["Forest", "Forest"]);
    let dream = scenario
        .add_creature_from_oracle(P0, "Walking Dream", 3, 3, WALKING_DREAM)
        .id();
    let bear = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    give_creatures(&mut scenario, creatures);
    let mut runner = scenario.build();
    for id in [dream, bear] {
        runner.state_mut().objects.get_mut(&id).unwrap().tapped = true;
    }
    runner.advance_to_upkeep();
    assert!(
        !runner.state().objects[&bear].tapped,
        "the untap step has happened"
    );
    runner.state().objects[&dream].tapped
}

#[test]
fn walking_dream_needs_two_creatures_with_one_opponent() {
    assert!(walking_dream_stays_tapped([0, 2, 0]));
    assert!(!walking_dream_stays_tapped([1, 1, 1]), "one creature each");
}

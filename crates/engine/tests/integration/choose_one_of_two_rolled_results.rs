//! CR 706.4 + CR 608.2d: "Roll two d12 and choose one result. ~ deals damage equal to that result to
//! each creature. Then create a number of Treasure tokens equal to the other result." The player sees
//! both results and chooses which one is used for what.

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::ChoiceType;
use engine::types::actions::GameAction;
use engine::types::card_type::CoreType;
use engine::types::counter::CounterType;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const RECKLESS: &str = "Roll two d12 and choose one result. Reckless Endeavor deals damage equal to that result to each creature. Then create a number of Treasure tokens equal to the other result.";
const GRAVE: &str = "Roll two d10 and choose one result. Return a creature card from your graveyard to the battlefield with a number of +1/+1 counters on it equal to that result. Then each opponent loses X life and you gain X life, where X is the other result.";
const ARCANE: &str = "Roll two d8 and choose one result. Draw cards equal to that result. Then you may cast an instant or sorcery spell with mana value less than or equal to the other result from your hand without paying its mana cost.";
const VALIANT: &str = "Roll two d6 and choose one result. Destroy each creature with power greater than or equal to that result. Then create a number of 2/2 white Knight creature tokens with vigilance equal to the other result.";
const WILD: &str = "Roll two d4 and choose one result. Create a number of 3/3 green Beast creature tokens equal to that result. Then search your library for a number of basic land cards equal to the other result, put them onto the battlefield tapped, then shuffle.";

const SEEDS: std::ops::Range<u64> = 0..8;

/// P0 casts the sorcery and chooses the higher or the lower result; two equal results aren't asked
/// for. The answer: the chosen result and the other one.
fn endeavor(
    seed: u64,
    (name, text): (&str, &str),
    higher: bool,
    fill: impl FnOnce(&mut GameScenario) -> Vec<ObjectId>,
) -> (GameRunner, Vec<ObjectId>, u32, u32) {
    let mut scenario = GameScenario::new_n_player(2, seed);
    scenario.at_phase(Phase::PreCombatMain);
    let cards = fill(&mut scenario);
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, name, false, text)
        .id();
    let mut runner = scenario.build();
    runner.cast(spell).resolve();
    let mut results: Vec<u32> = runner
        .state()
        .die_results_this_resolution
        .iter()
        .copied()
        .map(u32::from)
        .collect();
    results.sort_unstable();
    if results.is_empty() {
        // Two equal results: the whole spell was carried out without a question.
        assert!(!matches!(
            runner.state().waiting_for,
            WaitingFor::NamedChoice { .. }
        ));
        return (runner, cards, 0, 0);
    }
    let [low, high] = results[..] else {
        panic!("two dice: {results:?}");
    };
    let (chosen, other) = if higher { (high, low) } else { (low, high) };
    if low == high {
        return (runner, cards, chosen, other);
    }
    let WaitingFor::NamedChoice {
        player,
        choice_type,
        options,
        ..
    } = runner.state().waiting_for.clone()
    else {
        panic!("a result is chosen: {:?}", runner.state().waiting_for);
    };
    assert_eq!((player, choice_type), (P0, ChoiceType::DieResult));
    assert_eq!(options, [low.to_string(), high.to_string()]);
    runner
        .act(GameAction::ChooseOption {
            choice: chosen.to_string(),
        })
        .unwrap();
    (runner, cards, chosen, other)
}

fn tokens(runner: &GameRunner, power: Option<i32>) -> u32 {
    let state = runner.state();
    let of_kind = |id: &&ObjectId| {
        let object = &state.objects[id];
        object.is_token && object.power(Reader::Outside) == power
    };
    u32::try_from(state.battlefield.iter().filter(of_kind).count()).unwrap()
}

#[test]
fn damage_for_one_and_treasures_for_the_other() {
    let mut asked = 0;
    for seed in SEEDS {
        for higher in [false, true] {
            let (runner, wall, chosen, other) =
                endeavor(seed, ("Reckless Endeavor", RECKLESS), higher, |scenario| {
                    vec![scenario.add_creature(P1, "Wall", 0, 20).id()]
                });
            if chosen == 0 {
                continue;
            }
            asked += 1;
            let wall = &runner.state().objects[&wall[0]];
            assert_eq!(wall.damage_marked(Reader::Outside), chosen);
            assert_eq!(tokens(&runner, None), other);
        }
    }
    assert!(asked > 8, "the dice differ most of the time");
}

#[test]
fn counters_for_one_and_life_for_the_other() {
    for seed in SEEDS {
        let (mut runner, bear, chosen, other) =
            endeavor(seed, ("Grave Endeavor", GRAVE), true, |scenario| {
                vec![scenario.add_creature_to_graveyard(P0, "Bear", 2, 2).id()]
            });
        if chosen == 0 {
            continue;
        }
        if let WaitingFor::ChooseFromZoneChoice { cards, .. } = runner.state().waiting_for.clone() {
            runner.act(GameAction::SelectCards { cards }).unwrap();
        }
        let state = runner.state();
        let bear = &state.objects[&bear[0]];
        assert_eq!(bear.zone, Zone::Battlefield);
        let counters = bear.counters(Reader::Outside).get(&CounterType::Plus1Plus1);
        assert_eq!(counters.copied(), Some(chosen));
        let life = i32::try_from(other).unwrap();
        assert_eq!(
            [state.players[0].life, state.players[1].life],
            [20 + life, 20 - life]
        );
    }
}

#[test]
fn destroy_for_one_and_knights_for_the_other() {
    for seed in SEEDS {
        let (runner, creatures, chosen, other) =
            endeavor(seed, ("Valiant Endeavor", VALIANT), false, |scenario| {
                (1..=6)
                    .map(|power| scenario.add_creature(P1, "Elk", power, 9).id())
                    .collect()
            });
        if chosen == 0 {
            continue;
        }
        for (power, id) in (1u32..).zip(&creatures) {
            let there = runner.state().battlefield.contains(id);
            assert_eq!(there, power < chosen, "power {power}, chosen {chosen}");
        }
        assert_eq!(tokens(&runner, Some(2)), other);
    }
}

#[test]
fn beasts_for_one_and_lands_for_the_other() {
    for seed in SEEDS {
        let (mut runner, lands, chosen, other) =
            endeavor(seed, ("Wild Endeavor", WILD), false, |scenario| {
                (0..6)
                    .map(|_| {
                        scenario
                            .add_land_to_library_top(P0, "Forest")
                            .as_basic()
                            .with_subtypes(vec!["Forest"])
                            .id()
                    })
                    .collect()
            });
        if chosen == 0 {
            continue;
        }
        assert_eq!(tokens(&runner, Some(3)), chosen);
        let WaitingFor::SearchChoice { cards, count, .. } = runner.state().waiting_for.clone()
        else {
            panic!("a search: {:?}", runner.state().waiting_for);
        };
        assert_eq!(count, other as usize);
        runner
            .act(GameAction::SelectCards {
                cards: cards[..count].to_vec(),
            })
            .unwrap();
        let found = lands
            .iter()
            .map(|id| &runner.state().objects[id])
            .filter(|land| land.zone == Zone::Battlefield && land.tapped)
            .count();
        assert_eq!(found, count);
    }
}

#[test]
fn cards_for_one_and_a_free_spell_for_the_other() {
    for seed in SEEDS {
        let (mut runner, spells, chosen, other) =
            endeavor(seed, ("Arcane Endeavor", ARCANE), true, |scenario| {
                for _ in 0..12 {
                    scenario.add_card_to_library_top(P0, "Deck");
                }
                (1..=8)
                    .map(|value| {
                        scenario
                            .add_spell_to_hand_from_oracle(P0, "Insight", false, "Draw a card.")
                            .with_mana_cost(ManaCost::generic(value))
                            .id()
                    })
                    .collect()
            });
        if chosen == 0 {
            continue;
        }
        let drawn = runner.state().players[0].hand.len() - spells.len();
        assert_eq!(drawn, chosen as usize);
        if let WaitingFor::OptionalEffectChoice { .. } = runner.state().waiting_for {
            runner
                .act(GameAction::DecideOptionalEffect { accept: true })
                .unwrap();
        }
        let WaitingFor::EffectZoneChoice { cards, .. } = runner.state().waiting_for.clone() else {
            panic!("a spell is offered: {:?}", runner.state().waiting_for);
        };
        let mut offered: Vec<u32> = cards
            .iter()
            .map(|id| 1 + spells.iter().position(|spell| spell == id).unwrap() as u32)
            .collect();
        offered.sort_unstable();
        assert_eq!(offered, (1..=other).collect::<Vec<_>>());
    }
}

#[test]
fn treasures_are_artifacts() {
    let (runner, _, chosen, other) =
        endeavor(3, ("Reckless Endeavor", RECKLESS), true, |_| Vec::new());
    if chosen > 0 {
        let state = runner.state();
        let artifacts = state.battlefield.iter().filter(|id| {
            state.objects[id]
                .card_types
                .core_types
                .contains(&CoreType::Artifact)
        });
        assert_eq!(artifacts.count(), other as usize);
    }
}

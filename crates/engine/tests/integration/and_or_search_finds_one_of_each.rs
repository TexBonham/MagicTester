//! CR 701.23a + CR 608.2d: "Search your library for an Aura card and/or an Equipment card, reveal
//! them, put them into your hand". The player may find one card for each description: both, either
//! one, or none, but never two for the same one.

use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const AXGARD_ARMORY: &str = "This land enters tapped.\n{T}: Add {W}.\n{1}{R}{R}{W}, {T}, Sacrifice this land: Search your library for an Aura card and/or an Equipment card, reveal them, put them into your hand, then shuffle.";
const ALPINE_HOUNDMASTER: &str = "When this creature enters, you may search your library for a card named Alpine Watchdog and/or a card named Igneous Cur, reveal them, put them into your hand, then shuffle.\nWhenever this creature attacks, it gets +X/+0 until end of turn, where X is the number of other attacking creatures.";

/// Passes priority and says yes until the search asks.
fn to_the_search(runner: &mut GameRunner) {
    for _ in 0..12 {
        match runner.state().waiting_for.clone() {
            WaitingFor::SearchChoice { player: P0, .. } => return,
            WaitingFor::OptionalEffectChoice { player: P0, .. } => {
                runner
                    .act(GameAction::DecideOptionalEffect { accept: true })
                    .unwrap();
            }
            WaitingFor::Priority { .. } => {
                runner.act(GameAction::PassPriority).unwrap();
            }
            other => panic!("unexpected prompt {other:?}"),
        }
    }
    panic!("the search asked nothing");
}

fn hand(runner: &GameRunner) -> Vec<ObjectId> {
    let mut cards: Vec<ObjectId> = runner.state().players[0].hand.iter().copied().collect();
    cards.sort();
    cards
}

/// P0's library: two Auras, an Equipment and a land; the Armory's ability is searching.
fn armory() -> (GameRunner, [ObjectId; 4]) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let mana = [
        ManaType::Red,
        ManaType::Red,
        ManaType::White,
        ManaType::Colorless,
    ];
    scenario.with_mana_pool(
        P0,
        mana.map(|color| ManaUnit::new(color, ObjectId(0), false, vec![]))
            .to_vec(),
    );
    let [first, second] = ["Pacifism", "Holy Strength"].map(|name| {
        scenario
            .add_creature_to_library_top(P0, name, 0, 0)
            .as_enchantment()
            .with_subtypes(vec!["Aura"])
            .id()
    });
    let equipment = scenario
        .add_creature_to_library_top(P0, "Bonesplitter", 0, 0)
        .as_artifact()
        .with_subtypes(vec!["Equipment"])
        .id();
    let land = scenario.add_land_to_library_top(P0, "Forest").id();
    let armory = scenario
        .add_land_from_oracle(P0, "Axgard Armory", AXGARD_ARMORY)
        .id();
    let mut runner = scenario.build();
    runner
        .act(GameAction::ActivateAbility {
            source_id: armory,
            ability_index: 1,
            payment_mode: Default::default(),
        })
        .unwrap();
    to_the_search(&mut runner);
    (runner, [first, second, equipment, land])
}

#[test]
fn an_aura_and_an_equipment_can_both_be_found() {
    for take in [&[0, 2][..], &[1], &[2], &[]] {
        let (mut runner, cards) = armory();
        let cards: Vec<ObjectId> = take.iter().map(|i| cards[*i]).collect();
        runner
            .act(GameAction::SelectCards {
                cards: cards.clone(),
            })
            .unwrap();
        assert_eq!(hand(&runner), cards, "{take:?}");
        assert!(runner.state().stack.is_empty());
    }
}

#[test]
fn two_cards_for_one_description_are_refused() {
    for take in [[0, 1], [0, 3]] {
        let (mut runner, cards) = armory();
        let cards = take.map(|i| cards[i]).to_vec();
        assert!(runner.act(GameAction::SelectCards { cards }).is_err());
        assert_eq!(hand(&runner), []);
    }
}

#[test]
fn two_named_cards_can_both_be_found() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let dogs = ["Alpine Watchdog", "Igneous Cur"]
        .map(|name| scenario.add_creature_to_library_top(P0, name, 2, 2).id());
    scenario.add_card_to_library_top(P0, "Forest");
    let master = scenario
        .add_creature_to_hand_from_oracle(P0, "Alpine Houndmaster", 2, 2, ALPINE_HOUNDMASTER)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    runner.cast(master).commit();
    to_the_search(&mut runner);
    runner
        .act(GameAction::SelectCards {
            cards: dogs.to_vec(),
        })
        .unwrap();
    assert_eq!(hand(&runner), dogs);
    for id in dogs {
        assert_eq!(runner.state().objects[&id].zone, Zone::Hand);
    }
}

//! "Target creature card exiled with ~": the card is a target. The ability can't be activated
//! while there is none, the player chooses among several, and a target that has left exile stops it.

use engine::game::casting::can_activate_ability_now;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::{ManaColor, ManaCost};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const DARKNESS_CRYSTAL: &str = "Black spells you cast cost {1} less to cast.\nIf a nontoken creature an opponent controls would die, instead exile it and you gain 2 life.\n{4}{B}{B}, {T}: Put target creature card exiled with The Darkness Crystal onto the battlefield tapped under your control with two additional +1/+1 counters on it.";
const SHELOB: &str = "Whenever a nontoken creature an opponent controls dies, exile it.\n{2}{B}, Put a creature card exiled with Shelob into its owner's graveyard: Put two +1/+1 counters on Shelob. Draw a card.\n{X}{1}{B}: Put target creature card with mana value X exiled with Shelob onto the battlefield tapped under your control.";
const DINO_DNA: &str = "Imprint — {1}, {T}: Exile target creature card from a graveyard. Activate only as a sorcery.\n{6}: Create a token that's a copy of target creature card exiled with this artifact, except it's a 6/6 green Dinosaur creature with trample. Activate only as a sorcery.";
const NYLA: &str = "When Nyla enters, exile up to one target creature card from your graveyard. If you do, you lose X life and create X Clue tokens, where X is that card's mana value. (A Clue token is an artifact with \"{2}, Sacrifice this token: Draw a card.\")\nAt the beginning of your end step, if you control no Clues, return target card exiled with Nyla to its owner's hand.";
const MURDER: &str = "Destroy target creature.";

struct Table {
    runner: GameRunner,
    source: ObjectId,
    /// Creatures of P1 with mana value 2 and 4.
    creatures: [ObjectId; 2],
    murders: [ObjectId; 2],
}

fn table(lands: usize, source: impl FnOnce(&mut GameScenario) -> ObjectId) -> Table {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let source = source(&mut scenario);
    let creatures = [("Grizzly Bears", 2), ("Air Elemental", 4)].map(|(name, size)| {
        scenario
            .add_creature(P1, name, size, size)
            .with_mana_cost(ManaCost::generic(size as u32))
            .id()
    });
    let murders = [(); 2].map(|()| {
        scenario
            .add_spell_to_hand_from_oracle(P0, "Murder", true, MURDER)
            .id()
    });
    for _ in 0..lands {
        scenario.add_basic_land(P0, ManaColor::Black);
    }
    Table {
        runner: scenario.build(),
        source,
        creatures,
        murders,
    }
}

impl Table {
    fn murder(&mut self, which: usize) {
        self.runner
            .cast(self.murders[which])
            .target_object(self.creatures[which])
            .resolve();
        self.runner.advance_until_stack_empty();
        assert_eq!(
            self.runner.state().objects[&self.creatures[which]].zone,
            Zone::Exile
        );
    }

    fn can_activate(&self, ability_index: usize) -> bool {
        can_activate_ability_now(self.runner.state(), P0, self.source, ability_index)
    }
}

#[test]
fn the_darkness_crystal_asks_for_a_target_in_its_exile() {
    let mut table = table(6, |scenario| {
        scenario
            .add_artifact_from_oracle(P0, "The Darkness Crystal", DARKNESS_CRYSTAL)
            .id()
    });
    assert!(!table.can_activate(0), "no card is exiled with it");
    table.murder(0);
    table.murder(1);
    assert!(table.can_activate(0));
    let [bear, elemental] = table.creatures;
    let outcome = table
        .runner
        .activate(table.source, 0)
        .target_object(elemental)
        .resolve();
    outcome.assert_zone(&[elemental], Zone::Battlefield);
    outcome.assert_zone(&[bear], Zone::Exile);
    outcome.assert_controls(P0, elemental);
    outcome.assert_tapped(elemental, true);
    outcome.assert_counters(elemental, CounterType::Plus1Plus1, 2);
}

#[test]
fn a_target_that_left_exile_stops_the_ability() {
    let mut table = table(6, |scenario| {
        scenario
            .add_artifact_from_oracle(P0, "The Darkness Crystal", DARKNESS_CRYSTAL)
            .id()
    });
    table.murder(0);
    let bear = table.creatures[0];
    let runner = &mut table.runner;
    runner
        .act(GameAction::ActivateAbility {
            source_id: table.source,
            ability_index: 0,
            payment_mode: CastPaymentMode::Auto,
        })
        .unwrap();
    assert_eq!(runner.state().stack.len(), 1, "the only target is taken");
    let mut events = Vec::new();
    engine::game::zones::move_to_zone(runner.state_mut(), bear, Zone::Graveyard, &mut events);
    runner.advance_until_stack_empty();
    assert_eq!(runner.state().objects[&bear].zone, Zone::Graveyard);
}

#[test]
fn shelob_offers_the_mana_values_of_the_cards_it_exiled() {
    let mut table = table(8, |scenario| {
        scenario
            .add_creature_from_oracle(P0, "Shelob, Dread Weaver", 3, 3, SHELOB)
            .id()
    });
    assert!(!table.can_activate(1));
    table.murder(1);
    let runner = &mut table.runner;
    runner
        .act(GameAction::ActivateAbility {
            source_id: table.source,
            ability_index: 1,
            payment_mode: CastPaymentMode::Auto,
        })
        .unwrap();
    let WaitingFor::ChooseXValue { min, max, .. } = &runner.state().waiting_for else {
        panic!("X is announced, got {:?}", runner.state().waiting_for);
    };
    assert_eq!((*min, *max), (4, 4));
    runner.act(GameAction::ChooseX { value: 4 }).unwrap();
    runner.advance_until_stack_empty();
    let elemental = &runner.state().objects[&table.creatures[1]];
    assert_eq!(
        (elemental.zone, elemental.controller),
        (Zone::Battlefield, P0)
    );
}

#[test]
fn dino_dna_copies_the_chosen_card() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let dna = scenario
        .add_artifact_from_oracle(P0, "Dino DNA", DINO_DNA)
        .id();
    let cards = ["Grizzly Bears", "Centaur Courser"]
        .map(|name| scenario.add_creature_to_graveyard(P1, name, 3, 3).id());
    for _ in 0..8 {
        scenario.add_basic_land(P0, ManaColor::Green);
    }
    let mut runner = scenario.build();
    assert!(!can_activate_ability_now(runner.state(), P0, dna, 1));
    for card in cards {
        runner.activate(dna, 0).target_object(card).resolve();
        runner.state_mut().objects.get_mut(&dna).unwrap().tapped = false;
    }
    let outcome = runner.activate(dna, 1).target_object(cards[1]).resolve();
    let token = outcome
        .find_object(|object| object.is_token && object.zone == Zone::Battlefield)
        .expect("a token");
    let token_object = &outcome.state().objects[&token];
    assert_eq!(token_object.name, "Centaur Courser");
    assert!(token_object.has_keyword(&Keyword::Trample));
    outcome.assert_power_toughness(token, 6, 6);
    outcome.assert_zone(&cards, Zone::Exile);
}

#[test]
fn nyla_returns_the_card_at_the_end_step() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let nyla = scenario
        .add_creature_to_hand_from_oracle(P0, "Nyla, Shirshu Sleuth", 4, 5, NYLA)
        .id();
    let ornithopter = scenario
        .add_creature_to_graveyard(P0, "Ornithopter", 0, 2)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();
    runner.cast(nyla).target_object(ornithopter).resolve();
    runner.advance_until_stack_empty();
    assert_eq!(runner.state().objects[&ornithopter].zone, Zone::Exile);
    runner.advance_to_end_step();
    runner.advance_until_stack_empty();
    assert_eq!(runner.state().objects[&ornithopter].zone, Zone::Hand);
}

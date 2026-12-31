//! CR 614.1a + CR 122.1: "If you would get one or more counters / {E}, you get ... instead"
//! changes the counters put on its controller, and nothing else (Winding Constrictor, Izzet
//! Generatorium, Aether Refinery).

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::player::{PlayerCounterKind, PlayerId};

const WINDING_CONSTRICTOR: &str = "If one or more counters would be put on an artifact or creature you control, that many plus one of each of those kinds of counters are put on that permanent instead.\nIf you would get one or more counters, you get that many plus one of each of those kinds of counters instead.";
const IZZET_GENERATORIUM: &str = "If you would get one or more {E} (energy counters), you get that many plus one {E} instead.\n{T}: Draw a card. Activate only if you've paid or lost four or more {E} this turn.";
const AETHER_REFINERY: &str = "If you would get one or more {E} (energy counters), you get twice that many {E} instead.\n{T}: You get {E}, then you may pay one or more {E}. If you do, create an X/X black Aetherborn creature token, where X is the amount of {E} paid this way.";
const LIVE_FAST: &str = "You draw two cards, lose 2 life, and get {E}{E} (two energy counters).";
const PROLOGUE_TO_PHYRESIS: &str = "Each opponent gets a poison counter.\nDraw a card.";
const STEADY_PROGRESS: &str = "Proliferate. (Choose any number of permanents and/or players, then give each another counter of each kind already there.)\nDraw a card.";
const BATTLEGROWTH: &str = "Put a +1/+1 counter on target creature.";

#[derive(Clone, Copy)]
enum Card {
    Constrictor,
    Generatorium,
    Refinery,
}

fn put(scenario: &mut GameScenario, player: PlayerId, card: Card) -> ObjectId {
    match card {
        Card::Constrictor => scenario
            .add_creature_from_oracle(player, "Winding Constrictor", 2, 3, WINDING_CONSTRICTOR)
            .id(),
        Card::Generatorium => scenario
            .add_artifact_from_oracle(player, "Izzet Generatorium", IZZET_GENERATORIUM)
            .id(),
        Card::Refinery => scenario
            .add_artifact_from_oracle(player, "Aether Refinery", AETHER_REFINERY)
            .id(),
    }
}

fn board() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Forest", "Forest", "Forest", "Forest"]);
    }
    scenario
}

fn instant(scenario: &mut GameScenario, player: PlayerId, name: &str, text: &str) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(player, name, true, text)
        .with_mana_cost(ManaCost::generic(0))
        .id()
}

fn energy(runner: &GameRunner, player: PlayerId) -> u32 {
    runner.state().players[usize::from(player.0)].energy
}

fn poison(runner: &GameRunner, player: PlayerId) -> u32 {
    runner.state().players[usize::from(player.0)].player_counter(&PlayerCounterKind::Poison)
}

fn on_object(runner: &GameRunner, id: ObjectId, kind: &CounterType) -> u32 {
    runner.state().objects[&id]
        .counters(Reader::Outside)
        .get(kind)
        .copied()
        .unwrap_or(0)
}

/// P0 resolves "You get {E}{E}" while `owner` controls `cards`; returns P0's energy.
fn energy_from_live_fast(owner: PlayerId, cards: &[Card]) -> u32 {
    let mut scenario = board();
    for card in cards {
        put(&mut scenario, owner, *card);
    }
    let live_fast = instant(&mut scenario, P0, "Live Fast", LIVE_FAST);
    let mut runner = scenario.build();
    runner.cast(live_fast).resolve();
    assert_eq!(runner.life(P0), 18, "Live Fast resolved");
    energy(&runner, P0)
}

#[test]
fn you_get_more_energy() {
    assert_eq!(energy_from_live_fast(P0, &[]), 2);
    assert_eq!(energy_from_live_fast(P0, &[Card::Constrictor]), 3);
    assert_eq!(energy_from_live_fast(P0, &[Card::Generatorium]), 3);
    assert_eq!(energy_from_live_fast(P0, &[Card::Refinery]), 4);
    assert_eq!(
        energy_from_live_fast(P0, &[Card::Generatorium, Card::Generatorium]),
        4,
        "two Generatoriums add two"
    );
}

/// "If you would get": what an opponent gets stays as it is.
#[test]
fn an_opponent_gets_no_more_energy() {
    for card in [Card::Constrictor, Card::Generatorium, Card::Refinery] {
        assert_eq!(energy_from_live_fast(P1, &[card]), 2);
    }
}

/// An opponent gives P0 a poison counter. Constrictor counts every kind; the two {E} cards
/// name energy only.
fn poison_from_an_opponent(card: Card) -> u32 {
    let mut scenario = board();
    put(&mut scenario, P0, card);
    let prologue = instant(
        &mut scenario,
        P1,
        "Prologue to Phyresis",
        PROLOGUE_TO_PHYRESIS,
    );
    let mut runner = scenario.build();
    runner
        .act(GameAction::PassPriority)
        .expect("P0 passes to P1");
    runner.cast(prologue).resolve();
    assert_eq!(poison(&runner, P1), 0);
    poison(&runner, P0)
}

#[test]
fn poison_from_an_opponent_counts_for_constrictor_only() {
    assert_eq!(poison_from_an_opponent(Card::Constrictor), 2);
    assert_eq!(poison_from_an_opponent(Card::Generatorium), 1);
    assert_eq!(poison_from_an_opponent(Card::Refinery), 1);
}

/// Counters on permanents are the other sentence's business: one more on a creature, not two,
/// and none more from the {E} cards.
#[test]
fn counters_on_a_creature_are_changed_once() {
    for (card, expected) in [
        (Card::Constrictor, 2),
        (Card::Generatorium, 1),
        (Card::Refinery, 1),
    ] {
        let mut scenario = board();
        put(&mut scenario, P0, card);
        let bear = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
        let growth = instant(&mut scenario, P0, "Battlegrowth", BATTLEGROWTH);
        let mut runner = scenario.build();
        runner.cast(growth).target_object(bear).resolve();
        assert_eq!(on_object(&runner, bear, &CounterType::Plus1Plus1), expected);
    }
}

/// Proliferate with Winding Constrictor: the enchantment is neither artifact nor creature and
/// gets one counter; the player gets one plus one.
#[test]
fn proliferating_with_constrictor_gives_the_player_two_and_an_enchantment_one() {
    let quest = CounterType::Generic("quest".to_string());
    let mut scenario = board();
    put(&mut scenario, P0, Card::Constrictor);
    let enchantment = scenario
        .add_enchantment_from_oracle(P0, "Quest for the Holy Relic", "")
        .id();
    scenario.with_counter(enchantment, quest.clone(), 1);
    let progress = instant(&mut scenario, P0, "Steady Progress", STEADY_PROGRESS);
    let mut runner = scenario.build();
    runner.state_mut().players[0].energy = 1;

    runner.cast(progress).resolve();
    assert!(matches!(
        runner.state().waiting_for,
        WaitingFor::ProliferateChoice { player: P0, .. }
    ));
    runner
        .act(GameAction::SelectTargets {
            targets: vec![TargetRef::Object(enchantment), TargetRef::Player(P0)],
        })
        .expect("proliferate both");
    assert_eq!(on_object(&runner, enchantment, &quest), 2);
    assert_eq!(energy(&runner, P0), 3);
}

//! A legendary sorcery or instant can be cast only by a player who controls a legendary creature
//! or a legendary planeswalker; once it is cast, losing them changes nothing (rulings on Urza's
//! Ruinous Blast).

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

use crate::support::deck_play::{can_cast, cast, zone, Answers};

const RUINOUS_BLAST: &str = "(You may cast a legendary sorcery only if you control a legendary creature or planeswalker.)\nExile all nonland permanents that aren't legendary.";
const FATEFUL_STRIKE: &str = "(You may cast a legendary instant only if you control a legendary creature or planeswalker.)\nDestroy target creature. If its controller has more than four cards in hand, they exile cards from their hand equal to the difference.";

struct Table {
    scenario: GameScenario,
    blast: ObjectId,
    strike: ObjectId,
    /// A creature of each player that isn't legendary.
    bears: [ObjectId; 2],
}

fn table() -> Table {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let bears = [P0, P1].map(|player| scenario.add_creature(player, "Grizzly Bears", 2, 2).id());
    let mut legendary = |name: &str, instant: bool, text: &str| {
        scenario
            .add_spell_to_hand_from_oracle(P0, name, instant, text)
            .with_mana_cost(ManaCost::zero())
            .as_legendary()
            .id()
    };
    let blast = legendary("Urza's Ruinous Blast", false, RUINOUS_BLAST);
    let strike = legendary("Isildur's Fateful Strike", true, FATEFUL_STRIKE);
    Table {
        scenario,
        blast,
        strike,
        bears,
    }
}

fn castable(runner: &GameRunner, table: (ObjectId, ObjectId)) -> (bool, bool) {
    (can_cast(runner, table.0), can_cast(runner, table.1))
}

fn legend(scenario: &mut GameScenario, player: PlayerId) -> ObjectId {
    scenario
        .add_creature(player, "Isamaru, Hound of Konda", 2, 2)
        .as_legendary()
        .id()
}

#[test]
fn without_an_own_legend_a_legendary_spell_cant_be_cast() {
    let mut table = table();
    legend(&mut table.scenario, P1);
    let mut runner = table.scenario.build();
    assert_eq!(
        castable(&runner, (table.blast, table.strike)),
        (false, false)
    );
    runner
        .act(GameAction::CastSpell {
            object_id: table.blast,
            card_id: runner.state().objects[&table.blast].card_id,
            targets: vec![],
            payment_mode: Default::default(),
        })
        .expect_err("it is refused, too");
}

#[test]
fn a_legendary_creature_or_planeswalker_is_enough() {
    let mut with_creature = table();
    legend(&mut with_creature.scenario, P0);
    let runner = with_creature.scenario.build();
    assert_eq!(
        castable(&runner, (with_creature.blast, with_creature.strike)),
        (true, true)
    );

    let mut with_planeswalker = table();
    with_planeswalker
        .scenario
        .add_planeswalker_from_oracle(P0, "Gideon Blackblade", "Gideon", 4, "")
        .as_legendary();
    let runner = with_planeswalker.scenario.build();
    assert_eq!(
        castable(&runner, (with_planeswalker.blast, with_planeswalker.strike)),
        (true, true)
    );
}

#[test]
fn the_blast_resolves_when_the_legend_is_gone() {
    let mut table = table();
    let hound = legend(&mut table.scenario, P0);
    let murder = table
        .scenario
        .add_spell_to_hand_from_oracle(P1, "Murder", true, "Destroy target creature.")
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = table.scenario.build();
    runner
        .act(GameAction::CastSpell {
            object_id: table.blast,
            card_id: runner.state().objects[&table.blast].card_id,
            targets: vec![],
            payment_mode: Default::default(),
        })
        .expect("the Blast is cast");
    runner.act(GameAction::PassPriority).expect("no response");
    cast(&mut runner, murder, &mut Answers::targeting(&[hound]));
    assert_eq!(zone(&runner, hound), Zone::Graveyard);
    for bear in table.bears {
        assert_eq!(zone(&runner, bear), Zone::Exile);
    }
}

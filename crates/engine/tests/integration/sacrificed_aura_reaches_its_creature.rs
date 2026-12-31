//! "Sacrifice this Aura: Exile enchanted creature": the creature is the one the Aura was on before
//! it was sacrificed to pay for the ability, and nobody if that creature is gone when it resolves.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{
    activate, activate_until, cast, power_toughness, settle, zone, Answers,
};

const PATH: &str = "Enchant creature\nEnchanted creature can't attack or block.\n{5}, Sacrifice this Aura: Exile enchanted creature. Create a 1/1 white Ally creature token. Activate only during your turn.";
const PHANTOM_WINGS: &str = "Enchant creature\nEnchanted creature has flying.\nSacrifice this Aura: Return enchanted creature to its owner's hand.";
const BRIAR_SHIELD: &str = "Enchant creature\nEnchanted creature gets +1/+1.\nSacrifice this Aura: Enchanted creature gets +3/+3 until end of turn.";
const CARAPACE: &str = "Enchant creature\nEnchanted creature gets +0/+2.\nSacrifice this Aura: Regenerate enchanted creature.";
const UNSUMMON: &str = "Return target creature to its owner's hand.";
const MURDER: &str = "Destroy target creature.";

struct Board {
    runner: GameRunner,
    aura: ObjectId,
    host: ObjectId,
    other: ObjectId,
    answer: ObjectId,
}

/// The Aura was cast on a creature of the opponent; the opponent holds a free instant.
fn enchanted(name: &str, text: &str, (instant, instant_text): (&str, &str)) -> Board {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for _ in 0..5 {
        scenario.add_basic_land(P0, ManaColor::White);
    }
    let host = scenario.add_creature(P1, "Air Elemental", 4, 4).id();
    let other = scenario.add_creature(P1, "Grizzly Bears", 2, 2).id();
    let aura = scenario
        .add_enchantment_to_hand_from_oracle(P0, name, "")
        .with_subtypes(vec!["Aura"])
        .from_oracle_text_with_keywords(&["Enchant"], text)
        .with_mana_cost(ManaCost::zero())
        .id();
    let answer = scenario
        .add_spell_to_hand_from_oracle(P1, instant, true, instant_text)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    cast(&mut runner, aura, &mut Answers::targeting(&[host]));
    assert_eq!(zone(&runner, aura), Zone::Battlefield);
    Board {
        runner,
        aura,
        host,
        other,
        answer,
    }
}

fn opponent_casts(runner: &mut GameRunner, spell: ObjectId, target: ObjectId) {
    runner
        .act(GameAction::PassPriority)
        .expect("the opponent gets priority");
    cast(runner, spell, &mut Answers::targeting(&[target]));
}

fn allies(runner: &GameRunner) -> usize {
    let state = runner.state();
    state
        .battlefield
        .iter()
        .filter(|id| state.objects[id].is_token)
        .count()
}

#[test]
fn path_to_redemption_exiles_the_creature_it_was_on() {
    let mut board = enchanted("Path to Redemption", PATH, ("Unsummon", UNSUMMON));
    activate(&mut board.runner, board.aura, 0, &mut Answers::default());
    assert_eq!(zone(&board.runner, board.host), Zone::Exile);
    assert_eq!(zone(&board.runner, board.other), Zone::Battlefield);
    assert_eq!(allies(&board.runner), 1);

    // The creature leaves in response: only the Ally.
    let mut board = enchanted("Path to Redemption", PATH, ("Unsummon", UNSUMMON));
    let runner = &mut board.runner;
    activate_until(runner, board.aura, 0, "Priority", &mut Answers::default());
    opponent_casts(runner, board.answer, board.host);
    settle(runner, &mut Answers::default());
    assert_eq!(zone(runner, board.host), Zone::Hand);
    assert_eq!(allies(runner), 1);
}

#[test]
fn other_auras_reach_the_creature_they_were_on() {
    let mut board = enchanted("Phantom Wings", PHANTOM_WINGS, ("Murder", MURDER));
    activate(&mut board.runner, board.aura, 0, &mut Answers::default());
    assert_eq!(zone(&board.runner, board.host), Zone::Hand);

    let mut board = enchanted("Briar Shield", BRIAR_SHIELD, ("Murder", MURDER));
    activate(&mut board.runner, board.aura, 0, &mut Answers::default());
    assert_eq!(power_toughness(&board.runner, board.host), (7, 7));
    assert_eq!(power_toughness(&board.runner, board.other), (2, 2));

    let mut board = enchanted("Carapace", CARAPACE, ("Murder", MURDER));
    activate(&mut board.runner, board.aura, 0, &mut Answers::default());
    opponent_casts(&mut board.runner, board.answer, board.host);
    assert_eq!(zone(&board.runner, board.host), Zone::Battlefield);
}

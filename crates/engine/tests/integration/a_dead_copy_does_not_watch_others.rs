//! CR 113.6: "Whenever ~ or another nontoken creature you control leaves the battlefield" works on
//! the battlefield alone. A copy of the card in the graveyard or in exile doesn't see the others
//! leave (Rat King, Slagstone Refinery). The card sees itself leave (CR 603.10a).

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const RAT_KING: &str = "Menace\nWhenever Rat King or another nontoken creature you control leaves the battlefield, create a 1/1 black Rat creature token.\n{2}, Sacrifice a token: Draw a card.";
const SLAGSTONE_REFINERY: &str = "Whenever this artifact or another nontoken artifact you control is put into a graveyard from the battlefield or is put into exile from the battlefield, create a tapped Powerstone token. (It's an artifact with \"{T}: Add {C}. This mana can't be spent to cast a nonartifact spell.\")";
const OBLIVION_RING: &str = "When this enchantment enters, exile another target nonland permanent.\nWhen this enchantment leaves the battlefield, return the exiled card to the battlefield under its owner's control.";
const MURDER: &str = "Destroy target creature.";
const DAMNATION: &str = "Destroy all creatures. They can't be regenerated.";
const REVOKE_EXISTENCE: &str = "Exile target artifact or enchantment.";

fn board() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario
}

fn spell(scenario: &mut GameScenario, name: &str, text: &str) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(P0, name, true, text)
        .with_mana_cost(ManaCost::generic(0))
        .id()
}

fn tokens(runner: &GameRunner, name: &str) -> usize {
    let names = runner.battlefield_names();
    names.iter().filter(|found| *found == name).count()
}

/// P0 has Rat King and Goblin Piker, and two more Rat Kings in the graveyard and in exile.
fn rats_after(kill: impl FnOnce(&mut GameRunner, [ObjectId; 2], [ObjectId; 2])) -> usize {
    let mut scenario = board();
    let king = scenario
        .add_creature_from_oracle(P0, "Rat King, Pale Piper", 3, 3, RAT_KING)
        .id();
    let piker = scenario.add_creature(P0, "Goblin Piker", 2, 1).id();
    scenario
        .add_creature_to_graveyard(P0, "Rat King, Pale Piper", 3, 3)
        .from_oracle_text(RAT_KING);
    scenario
        .add_creature_to_exile(P0, "Rat King, Pale Piper", 3, 3)
        .from_oracle_text(RAT_KING);
    let spells = [
        spell(&mut scenario, "Murder", MURDER),
        spell(&mut scenario, "Damnation", DAMNATION),
    ];
    let mut runner = scenario.build();
    kill(&mut runner, [king, piker], spells);
    runner.advance_until_stack_empty();
    tokens(&runner, "Rat")
}

#[test]
fn only_the_rat_king_on_the_battlefield_sees_a_creature_leave() {
    let rats = rats_after(|runner, [_, piker], [murder, _]| {
        runner.cast(murder).target_object(piker).resolve();
    });
    assert_eq!(rats, 1);
}

#[test]
fn rat_king_sees_itself_leave() {
    let rats = rats_after(|runner, [king, _], [murder, _]| {
        runner.cast(murder).target_object(king).resolve();
    });
    assert_eq!(rats, 1);
}

#[test]
fn rat_king_sees_what_leaves_with_it() {
    let rats = rats_after(|runner, _, [_, damnation]| {
        runner.cast(damnation).resolve();
    });
    assert_eq!(rats, 2);
}

#[test]
fn a_refinery_in_the_graveyard_makes_no_powerstone() {
    for (on_the_battlefield, expected) in [(false, 0), (true, 1)] {
        let mut scenario = board();
        if on_the_battlefield {
            scenario.add_artifact_from_oracle(P0, "Slagstone Refinery", SLAGSTONE_REFINERY);
        }
        scenario
            .add_artifact_to_graveyard(P0, "Slagstone Refinery")
            .from_oracle_text(SLAGSTONE_REFINERY);
        let artifact = scenario
            .add_artifact_from_oracle(P0, "Test Artifact", "")
            .id();
        let revoke = spell(&mut scenario, "Revoke Existence", REVOKE_EXISTENCE);
        let mut runner = scenario.build();
        runner.cast(revoke).target_object(artifact).resolve();
        runner.advance_until_stack_empty();
        assert_eq!(runner.state().objects[&artifact].zone, Zone::Exile);
        assert_eq!(tokens(&runner, "Powerstone"), expected);
    }
}

/// An ability about its own source alone still works from where the source went.
#[test]
fn oblivion_ring_gives_the_card_back() {
    let mut scenario = board();
    let giant = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    let ring = scenario
        .add_enchantment_to_hand_from_oracle(P0, "Oblivion Ring", OBLIVION_RING)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let revoke = spell(&mut scenario, "Revoke Existence", REVOKE_EXISTENCE);
    let mut runner = scenario.build();
    runner.cast(ring).commit();
    runner.advance_until_stack_empty();
    if runner.state().objects[&giant].zone == Zone::Battlefield {
        runner
            .choose_first_legal_target()
            .expect("the Giant is the only other permanent");
        runner.advance_until_stack_empty();
    }
    assert_eq!(runner.state().objects[&giant].zone, Zone::Exile);
    runner.cast(revoke).target_object(ring).resolve();
    runner.advance_until_stack_empty();
    assert_eq!(runner.state().objects[&giant].zone, Zone::Battlefield);
}

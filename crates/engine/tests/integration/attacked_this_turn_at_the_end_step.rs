//! CR 603.7a + CR 608.2h: "At the beginning of the next end step, destroy that creature if it
//! attacked this turn" sets up the delayed ability whatever has happened so far. Whether the
//! creature attacked is looked up as the delayed ability resolves (Berserk, Nettling Imp,
//! Norritt). The same goes for every other gate behind a delayed instruction (Angrath, the
//! Flame-Chained; Sauron, the Necromancer).

use engine::game::combat::AttackTarget;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const BERSERK: &str = "Cast this spell only before the combat damage step.\nTarget creature gains trample and gets +X/+0 until end of turn, where X is its power. At the beginning of the next end step, destroy that creature if it attacked this turn.";
const NETTLING_IMP: &str = "{T}: Choose target non-Wall creature the active player has controlled continuously since the beginning of the turn. That creature attacks this turn if able. Destroy it at the beginning of the next end step if it didn't attack this turn. Activate only during an opponent's turn, before attackers are declared.";
const NORRITT: &str = "{T}: Untap target blue creature.\n{T}: Choose target non-Wall creature the active player has controlled continuously since the beginning of the turn. That creature attacks this turn if able. Destroy it at the beginning of the next end step if it didn't attack this turn. Activate only before attackers are declared.";
const SAURON: &str = "Menace\nWhenever Sauron attacks, exile target creature card from your graveyard. Create a tapped and attacking token that's a copy of that card, except it's a 3/3 black Wraith with menace. At the beginning of the next end step, exile that token unless Sauron is your Ring-bearer.";
const ANGRATH: &str = "[+1]: Each opponent discards a card and loses 2 life.\n[−3]: Gain control of target creature until end of turn. Untap it. It gains haste until end of turn. Sacrifice it at the beginning of the next end step if it has mana value 3 or less.\n[−8]: Each opponent loses life equal to the number of cards in their graveyard.";

/// P0's turn with a 2/2 that attacks or stays home, up to the end step. Returns where it is
/// after the end step's abilities have resolved.
fn after_the_end_step(runner: &mut GameRunner, creature: ObjectId, attacks: bool) -> Zone {
    // Without a creature that could attack there is no declaration to answer.
    if !runner.state().objects[&creature].tapped {
        let attackers = if attacks {
            vec![(creature, AttackTarget::Player(P1))]
        } else {
            vec![]
        };
        runner.advance_to_combat();
        runner
            .declare_attackers(&attackers)
            .expect("the attack is legal");
        runner.combat_damage();
    }
    runner.advance_to_end_step();
    assert_eq!(runner.state().phase, Phase::End);
    assert_eq!(
        runner.state().stack.len(),
        1,
        "the delayed ability triggers either way"
    );
    runner.advance_until_stack_empty();
    runner.state().objects[&creature].zone
}

fn berserk(attacks: bool) -> Zone {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let creature = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let berserk = scenario
        .add_spell_to_hand_from_oracle(P0, "Berserk", true, BERSERK)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();
    runner.cast(berserk).target_object(creature).resolve();
    let zone = after_the_end_step(&mut runner, creature, attacks);
    assert_eq!(runner.life(P1), if attacks { 16 } else { 20 });
    zone
}

#[test]
fn berserk_before_combat_destroys_the_creature_that_attacks_later() {
    assert_eq!(berserk(true), Zone::Graveyard);
    assert_eq!(berserk(false), Zone::Battlefield);
}

/// On P0's turn P1's Imp chooses P0's creature. A tapped creature can't attack.
fn chosen_by_an_imp(name: &str, text: &str, ability: usize, attacks: bool) -> Zone {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let creature = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let imp = scenario.add_creature_from_oracle(P1, name, 1, 1, text).id();
    let mut runner = scenario.build();
    if !attacks {
        runner
            .state_mut()
            .objects
            .get_mut(&creature)
            .unwrap()
            .tapped = true;
    }
    runner
        .act(GameAction::PassPriority)
        .expect("P0 passes to P1");
    runner
        .activate(imp, ability)
        .target_object(creature)
        .resolve();
    after_the_end_step(&mut runner, creature, attacks)
}

#[test]
fn a_creature_that_attacks_survives_nettling_imp() {
    for (name, text, ability) in [("Nettling Imp", NETTLING_IMP, 0), ("Norritt", NORRITT, 1)] {
        assert_eq!(
            chosen_by_an_imp(name, text, ability, true),
            Zone::Battlefield,
            "{name}: it attacked"
        );
        assert_eq!(
            chosen_by_an_imp(name, text, ability, false),
            Zone::Graveyard,
            "{name}: it didn't attack"
        );
    }
}

/// The same place for another question: Angrath's "if it has mana value 3 or less" is
/// answered at the end step, too.
#[test]
fn angrath_sacrifices_only_a_cheap_creature() {
    for (mana_value, zone) in [(3, Zone::Graveyard), (4, Zone::Battlefield)] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let angrath = scenario
            .add_planeswalker_from_oracle(P0, "Angrath, the Flame-Chained", "Angrath", 4, ANGRATH)
            .id();
        let creature = scenario
            .add_creature(P1, "Grizzly Bears", 2, 2)
            .with_mana_cost(ManaCost::generic(mana_value))
            .id();
        let mut runner = scenario.build();
        runner
            .activate(angrath, 1)
            .target_object(creature)
            .resolve();
        assert_eq!(runner.state().objects[&creature].controller, P0);
        assert_eq!(after_the_end_step(&mut runner, creature, false), zone);
    }
}

/// "Unless" is the same gate turned round. Ruling: the token is exiled "unless Sauron, the
/// Necromancer is your Ring-bearer at the time that the ability resolves".
#[test]
fn sauron_keeps_the_token_when_he_bears_the_ring_at_the_end_step() {
    for (bears_at_attack, bears_at_end, tokens) in [(false, true, 1), (true, false, 0)] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let sauron = scenario
            .add_creature_from_oracle(P0, "Sauron, the Necromancer", 4, 4, SAURON)
            .id();
        let card = scenario
            .add_creature_to_graveyard(P0, "Grizzly Bears", 2, 2)
            .id();
        let mut runner = scenario.build();
        let bear_the_ring = |runner: &mut GameRunner, bears: bool| {
            runner
                .state_mut()
                .ring_bearer
                .insert(P0, bears.then_some(sauron));
        };
        let wraiths = |runner: &GameRunner| {
            runner
                .battlefield_names()
                .iter()
                .filter(|name| name.as_str() == "Grizzly Bears")
                .count()
        };

        bear_the_ring(&mut runner, bears_at_attack);
        runner.advance_to_combat();
        runner
            .declare_attackers(&[(sauron, AttackTarget::Player(P1))])
            .expect("Sauron attacks");
        if matches!(
            runner.state().waiting_for,
            WaitingFor::TriggerTargetSelection { .. }
        ) {
            runner
                .choose_first_legal_target()
                .expect("target the creature card");
        }
        runner.advance_until_stack_empty();
        assert_eq!(runner.state().objects[&card].zone, Zone::Exile);
        assert_eq!(wraiths(&runner), 1, "the token has come");

        runner.combat_damage();
        bear_the_ring(&mut runner, bears_at_end);
        runner.advance_to_end_step();
        assert_eq!(runner.state().stack.len(), 1, "the delayed ability waits");
        runner.advance_until_stack_empty();
        assert_eq!(wraiths(&runner), tokens, "Ring-bearer now: {bears_at_end}");
    }
}

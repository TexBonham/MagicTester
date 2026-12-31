//! "Samut deals 2 damage divided as you choose among one or two targets.": a loyalty ability asks
//! for the division like any other ability, and doesn't deal the whole damage to each target.

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::phase::Phase;

use crate::support::deck_play::{activate_until, settle, Answers};

const SAMUT: &str = "[+1]: Up to one target creature gains double strike until end of turn.\n[−2]: Samut deals 2 damage divided as you choose among one or two targets.\n[−7]: Search your library for up to two creature and/or planeswalker cards, put them onto the battlefield, then shuffle.";
const CHANDRA: &str = "[+2]: Add {R}{R}{R}. Exile the top three cards of your library. Choose one. You may play that card this turn.\n[+1]: Create a token that's a copy of target creature you control, except it has haste and \"At the beginning of the end step, sacrifice this token.\"\n[−4]: Chandra deals 8 damage divided as you choose among any number of target creatures and/or planeswalkers.";

#[test]
fn two_targets_share_the_damage() {
    for (name, subtype, text, index, loyalty, shares) in [
        ("Samut, the Tested", "Samut", SAMUT, 1, 4, [1, 1]),
        ("Chandra, Flameshaper", "Chandra", CHANDRA, 2, 6, [3, 5]),
    ] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let walker = scenario
            .add_planeswalker_from_oracle(P0, name, subtype, loyalty, text)
            .id();
        let targets = [(); 2].map(|()| scenario.add_vanilla(P1, 1, 9));
        let mut runner = scenario.build();

        let mut answers = Answers::targeting(&targets);
        activate_until(&mut runner, walker, index, "DistributeAmong", &mut answers);
        assert!(matches!(
            &runner.state().waiting_for,
            WaitingFor::DistributeAmong { total, .. } if *total == shares.iter().sum::<u32>()
        ));
        runner
            .act(GameAction::DistributeAmong {
                distribution: targets
                    .map(TargetRef::Object)
                    .into_iter()
                    .zip(shares)
                    .collect(),
            })
            .expect("the damage is divided");
        settle(&mut runner, &mut answers);
        assert_eq!(
            targets.map(|id| runner.state().objects[&id].damage_marked(Reader::Outside)),
            shares,
            "{name}"
        );
        assert_eq!(
            runner.state().objects[&walker].loyalty(Reader::Outside),
            Some(loyalty - if index == 1 { 2 } else { 4 })
        );
    }
}

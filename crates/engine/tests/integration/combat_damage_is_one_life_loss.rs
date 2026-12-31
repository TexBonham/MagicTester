//! CR 510.2 + CR 603.2c: combat damage is dealt at once, so a player who is hit by several
//! creatures loses life once, by the whole amount. "Whenever an opponent loses life" (Exquisite
//! Blood, Hela) triggers once for each such player, and "exactly 1 life" (Ob Nixilis) reads the
//! sum. Life gained is counted by source (ruling of Ajani's Pridemate).

use engine::game::combat::AttackTarget;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::phase::Phase;
use engine::types::PlayerId;

const P2: PlayerId = PlayerId(2);

const EXQUISITE_BLOOD: &str = "Whenever an opponent loses life, you gain that much life.";
const AJANIS_PRIDEMATE: &str = "Whenever you gain life, put a +1/+1 counter on this creature.";
const OB_NIXILIS: &str = "Flying, trample\nWhenever one or more opponents each lose exactly 1 life, put a +1/+1 counter on Ob Nixilis. Exile the top card of your library. Until your next end step, you may play that card.";
const HELA: &str = "Whenever a player loses life during your turn, you may create that many tapped 2/2 black Zombie creature tokens. Do this only once each turn.";
const VENGEFUL_WARCHIEF: &str =
    "Whenever you lose life for the first time each turn, put a +1/+1 counter on this creature.";

fn table(players: u8) -> GameScenario {
    let mut scenario = GameScenario::new_n_player(players, 42);
    scenario.at_phase(Phase::PreCombatMain);
    for player in 0..players {
        scenario.with_library_top(PlayerId(player), &["Library Card"; 6]);
    }
    scenario
}

/// P0 attacks with one 1/1 for each entry; the combat damage and all that it triggers resolve.
fn attack(
    mut scenario: GameScenario,
    keywords: &[Option<Keyword>],
    defenders: &[PlayerId],
) -> GameRunner {
    let attackers: Vec<(ObjectId, AttackTarget)> = defenders
        .iter()
        .enumerate()
        .map(|(at, defender)| {
            let mut creature = scenario.add_creature(P0, "Test Attacker", 1, 1);
            if let Some(Some(keyword)) = keywords.get(at) {
                creature.with_keyword(keyword.clone());
            }
            (creature.id(), AttackTarget::Player(*defender))
        })
        .collect();
    let mut runner = scenario.build();
    runner.advance_to_combat();
    runner.declare_attackers(&attackers).expect("the attack");
    for _ in 0..10 {
        runner.combat_damage();
        match runner.state().waiting_for {
            WaitingFor::OptionalEffectChoice { .. } => {
                runner
                    .act(GameAction::DecideOptionalEffect { accept: true })
                    .expect("P0 says yes");
            }
            WaitingFor::DeclareBlockers { .. } => {
                runner.declare_blockers(&[]).expect("no blocks");
            }
            _ => break,
        }
    }
    assert_eq!(runner.state().phase, Phase::EndCombat);
    runner
}

fn plus_counters(runner: &GameRunner, id: ObjectId) -> u32 {
    let counters = runner.state().objects[&id].counters(Reader::Outside);
    counters.get(&CounterType::Plus1Plus1).copied().unwrap_or(0)
}

/// P0 has Exquisite Blood; Ajani's Pridemate counts how often P0 gains life.
fn exquisite_blood(keywords: &[Option<Keyword>], defenders: &[PlayerId]) -> (i32, u32) {
    let mut scenario = table(3);
    scenario.add_enchantment_from_oracle(P0, "Exquisite Blood", EXQUISITE_BLOOD);
    let pridemate = scenario
        .add_creature_from_oracle(P0, "Ajani's Pridemate", 2, 2, AJANIS_PRIDEMATE)
        .id();
    let runner = attack(scenario, keywords, defenders);
    (runner.life(P0), plus_counters(&runner, pridemate))
}

#[test]
fn exquisite_blood_gains_once_for_three_attackers() {
    assert_eq!(exquisite_blood(&[], &[P1, P1, P1]), (23, 1));
}

#[test]
fn exquisite_blood_gains_once_for_each_player_hit() {
    assert_eq!(exquisite_blood(&[], &[P1, P1, P2]), (23, 2));
}

/// The first strike damage and the regular damage are two events.
#[test]
fn exquisite_blood_gains_once_for_each_damage_step() {
    let keywords = [Some(Keyword::FirstStrike)];
    assert_eq!(exquisite_blood(&keywords, &[P1, P1, P1]), (23, 2));
}

/// Ruling: "if two creatures you control with lifelink deal combat damage at the same time, Ajani's
/// Pridemate's ability will trigger twice"; Exquisite Blood adds the third gain.
#[test]
fn lifelink_is_still_one_gain_for_each_creature() {
    let keywords = [Some(Keyword::Lifelink), Some(Keyword::Lifelink)];
    assert_eq!(exquisite_blood(&keywords, &[P1, P1]), (24, 3));
}

/// Ruling: "if three 1/1 creatures deal combat damage to an opponent, that player loses 3 life. Ob
/// Nixilis's ability won't trigger."
#[test]
fn ob_nixilis_adds_up_the_combat_damage() {
    for (defenders, expected) in [
        (vec![P1, P1, P1], 0),
        (vec![P1], 1),
        (vec![P1, P1, P2], 1),
        (vec![P1, P2], 1),
    ] {
        let mut scenario = table(3);
        let ob = scenario
            .add_creature_from_oracle(P0, "Ob Nixilis, Captive Kingpin", 4, 3, OB_NIXILIS)
            .id();
        let runner = attack(scenario, &[], &defenders);
        assert_eq!(plus_counters(&runner, ob), expected, "{defenders:?}");
    }
}

/// "That many", once each turn: the whole loss counts, not the first attacker's share.
#[test]
fn hela_makes_a_zombie_for_each_life_lost() {
    let mut scenario = table(2);
    scenario.add_creature_from_oracle(P0, "Hela, Mistress of Darkness", 6, 6, HELA);
    let runner = attack(scenario, &[], &[P1, P1, P1]);
    let names = runner.battlefield_names();
    assert_eq!(names.iter().filter(|name| *name == "Zombie").count(), 3);
}

#[test]
fn the_first_loss_of_the_turn_is_still_found() {
    let mut scenario = table(2);
    let warchief = scenario
        .add_creature_from_oracle(P1, "Vengeful Warchief", 4, 4, VENGEFUL_WARCHIEF)
        .id();
    let mut runner = attack(scenario, &[], &[P1, P1]);
    runner.advance_until_stack_empty();
    assert_eq!(plus_counters(&runner, warchief), 1);
}

//! Saving mana that an effect keeps in the pool.
//!
//! Mana that nobody spends is lost with the step, so the bot never taps a land ahead of
//! need, and the engine doesn't offer it. With an effect that keeps it (it stays, or it
//! becomes another color) every source that stays untapped at the end of the main phase is
//! a mana less for the next turn.

use engine::ai_support::AiDecisionContract;
use engine::game::game_object::GameObject;
use engine::game::object_reads::Reader;
use engine::game::turns::unspent_mana_stays;
use engine::types::actions::GameAction;
use engine::types::card_type::CoreType;
use engine::types::game_state::{
    GameState, ManaAbilityResume, ManaChoice, ManaChoiceContext, WaitingFor,
};
use engine::types::mana::{ManaSourceOutput, ManaType, StepEndManaAction};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;

use crate::config::{AiConfig, Goal};

/// A creature with that much power deals more damage in combat than its mana is worth.
const POWER_TO_ATTACK_WITH: i32 = 2;

/// Before a seat that plays to win fast leaves its main phase, it taps what is left for mana
/// that stays, one source at a time. Any other choice, and any other seat's, comes back as
/// it was.
pub(crate) fn save_mana_before_passing(
    state: &GameState,
    config: &AiConfig,
    contract: AiDecisionContract,
    choice: GameAction,
) -> (AiDecisionContract, GameAction) {
    if config.goal != Goal::WinFast {
        return (contract, choice);
    }
    if let WaitingFor::ChooseManaColor {
        context: ManaChoiceContext::ManaAbility(ability),
        ..
    } = &state.waiting_for
    {
        // Such a seat only taps something by itself to save its mana. What it pays for
        // resumes elsewhere.
        let choice = match ability.resume {
            ManaAbilityResume::Priority => a_color_that_stays(state, &contract).unwrap_or(choice),
            _ => choice,
        };
        return (contract, choice);
    }
    if choice != GameAction::PassPriority {
        return (contract, choice);
    }
    let taps = AiDecisionContract::issue_mana_to_keep(state, contract.semantic_owner);
    let tap = taps
        .candidates
        .iter()
        .map(|candidate| &candidate.action)
        .find(|action| is_time_for(state, taps.semantic_owner, action))
        .cloned();
    match tap {
        Some(tap) => (taps, tap),
        None => (contract, choice),
    }
}

/// Of the colors that the tapped source offers, one that stays in the pool; best one that
/// stays as it is.
fn a_color_that_stays(state: &GameState, contract: &AiDecisionContract) -> Option<GameAction> {
    let stays = |action: &GameAction| match action {
        GameAction::ChooseManaColor { choice, .. } => {
            let mana = match choice {
                ManaChoice::SingleColor(mana) => std::slice::from_ref(mana),
                ManaChoice::Combination(mana) => mana.as_slice(),
            };
            mana.iter()
                .filter_map(|&mana| unspent_mana_stays(state, contract.semantic_owner, mana))
                .map(|action| match action {
                    StepEndManaAction::Transform(_) => 1,
                    StepEndManaAction::Retain => 2,
                })
                .max()
        }
        _ => None,
    };
    contract
        .candidates
        .iter()
        .map(|candidate| &candidate.action)
        .filter_map(|action| Some((stays(action)?, action)))
        .reduce(|best, other| if other.0 > best.0 { other } else { best })
        .map(|(_, action)| action.clone())
}

/// Mana that stays what it is can be saved before combat. What becomes other mana could no
/// longer pay for the colors of a card that combat brings, and an attacker isn't tapped
/// before it attacks.
fn is_time_for(state: &GameState, player: PlayerId, tap: &GameAction) -> bool {
    let (GameAction::TapLandForMana { selection, .. }
    | GameAction::ActivateManaSource { selection }) = tap
    else {
        return false;
    };
    if state.phase == Phase::PostCombatMain {
        return true;
    }
    let stays_as_it_is =
        |mana: ManaType| unspent_mana_stays(state, player, mana) == Some(StepEndManaAction::Retain);
    let makes_what_stays = match &selection.output {
        ManaSourceOutput::Concrete(mana) => selection
            .atomic_combination
            .as_deref()
            .unwrap_or(std::slice::from_ref(mana))
            .iter()
            .any(|&mana| stays_as_it_is(mana)),
        // The tap is only offered if one of its colors stays.
        ManaSourceOutput::DeferredColorChoice { .. } => {
            ManaType::ALL.into_iter().any(stays_as_it_is)
        }
    };
    makes_what_stays
        && !state
            .objects
            .get(&selection.source.object_id)
            .is_some_and(is_an_attacker)
}

fn is_an_attacker(source: &GameObject) -> bool {
    source.card_types.core_types.contains(&CoreType::Creature)
        && source.power(Reader::Outside).unwrap_or(0) >= POWER_TO_ATTACK_WITH
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};
    use std::ops::ControlFlow;

    use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
    use engine::types::identifiers::ObjectId;
    use engine::types::mana::{ManaColor, ManaCost, ManaCostShard};
    use rand::rngs::StdRng;
    use rand::SeedableRng;

    use super::*;
    use crate::auto_play::run_ai_action;
    use crate::config::{create_config, AiDifficulty, Platform};
    use crate::session::AiSession;

    const KEEPS_GREEN: &str = "Players don't lose unspent green mana as steps and phases end.";
    const TURNS_BLUE: &str = "If you would lose unspent mana, that mana becomes blue instead.";

    /// Three Forests, an Island and what `things` adds, in the bot's first main phase.
    fn board(keeper: Option<&str>, things: impl FnOnce(&mut GameScenario)) -> GameRunner {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        for color in [ManaColor::Green; 3].into_iter().chain([ManaColor::Blue]) {
            scenario.add_basic_land(P0, color);
        }
        for player in [P0, P1] {
            for _ in 0..10 {
                scenario.add_card_to_library_top(player, "Unknown Card");
            }
        }
        if let Some(oracle) = keeper {
            scenario.add_enchantment_from_oracle(P0, "Made-up Well", oracle);
        }
        things(&mut scenario);
        scenario.build()
    }

    fn tapped_by(action: &GameAction) -> Option<ObjectId> {
        match action {
            GameAction::TapLandForMana { selection, .. }
            | GameAction::ActivateManaSource { selection } => Some(selection.source.object_id),
            _ => None,
        }
    }

    fn offered(contract: &AiDecisionContract) -> Vec<ObjectId> {
        contract
            .candidates
            .iter()
            .filter_map(|candidate| tapped_by(&candidate.action))
            .collect()
    }

    fn names(state: &GameState, ids: &[ObjectId]) -> Vec<String> {
        let mut names: Vec<_> = ids
            .iter()
            .map(|id| state.objects[id].name.clone())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn taps_for_later_are_only_offered_to_who_asks_and_only_for_mana_that_stays() {
        let sources = |scenario: &mut GameScenario| {
            scenario.add_land_from_oracle(P0, "Two Colors", "{T}: Add {G} or {U}.");
            scenario.add_artifact_from_oracle(P0, "Rock", "{T}: Add {G}.");
            scenario.add_artifact_from_oracle(P0, "Any Rock", "{T}: Add one mana of any color.");
            scenario.add_artifact_from_oracle(P0, "Grey Rock", "{T}: Add {C}.");
            scenario.add_artifact_from_oracle(
                P0,
                "Petal",
                "{T}, Sacrifice this artifact: Add {G}.",
            );
            scenario.add_artifact_from_oracle(P0, "Filter", "{1}, {T}: Add {G}{G}.");
            scenario.add_land_from_oracle(P0, "Painful", "{T}, Pay 1 life: Add {G}.");
        };
        let runner = board(Some(KEEPS_GREEN), sources);
        let state = runner.state();
        let asked = AiDecisionContract::issue_mana_to_keep(state, P0);
        assert_eq!(
            names(state, &offered(&asked)),
            [
                "Any Rock",
                "Forest",
                "Forest",
                "Forest",
                "Rock",
                "Two Colors"
            ]
        );
        for candidate in &asked.candidates {
            assert!(asked.permits(state, P0, &candidate.action));
        }
        // The ordinary list has none of them, and it is the same as without the enchantment.
        assert!(offered(&AiDecisionContract::issue(state, P0)).is_empty());

        let without = board(None, sources);
        let asked = AiDecisionContract::issue_mana_to_keep(without.state(), P0);
        assert!(asked.candidates.is_empty());
        // Nor is it for the other player, or at another time.
        assert!(AiDecisionContract::issue_mana_to_keep(state, P1)
            .candidates
            .is_empty());
        let mut upkeep = state.clone();
        upkeep.phase = Phase::Upkeep;
        assert!(AiDecisionContract::issue_mana_to_keep(&upkeep, P0)
            .candidates
            .is_empty());
    }

    /// Plays the bot's main phase from `phase` on until it leaves it, and says what it did.
    fn main_phase(runner: &mut GameRunner, phase: Phase, config: AiConfig) -> Vec<GameAction> {
        let state = runner.state_mut();
        state.phase = phase;
        let seats = HashSet::from([P0, P1]);
        let passive = create_config(AiDifficulty::Passive, Platform::Native).into_measurement(1);
        let configs = HashMap::from([(P0, config), (P1, passive)]);
        let session = AiSession::arc_from_game(state);
        let mut rng = StdRng::seed_from_u64(1);
        let mut done = Vec::new();
        while state.phase == phase {
            let ControlFlow::Continue(result) =
                run_ai_action(state, &seats, &configs, &mut rng, &session)
            else {
                panic!("the bot stops at {:?}", state.waiting_for);
            };
            if result.actor == P0 {
                done.push(result.action);
            }
        }
        done
    }

    fn easy() -> AiConfig {
        create_config(AiDifficulty::Easy, Platform::Native).into_measurement(1)
    }

    fn taps(actions: &[GameAction]) -> usize {
        actions.iter().filter_map(tapped_by).count()
    }

    #[test]
    fn a_seat_that_wants_to_win_fast_saves_the_mana_that_stays() {
        let mut runner = board(Some(KEEPS_GREEN), |_| {});
        let done = main_phase(&mut runner, Phase::PreCombatMain, easy().winning_fast());
        assert_eq!(taps(&done), 3, "{done:?}");
        let pool = &runner.state().players[usize::from(P0.0)].mana_pool;
        assert_eq!(pool.total(), 3, "it is still there in combat");

        let mut runner = board(Some(KEEPS_GREEN), |_| {});
        let done = main_phase(&mut runner, Phase::PreCombatMain, easy());
        assert_eq!(taps(&done), 0, "{done:?}");
        let mut runner = board(None, |_| {});
        let done = main_phase(&mut runner, Phase::PreCombatMain, easy().winning_fast());
        assert_eq!(taps(&done), 0, "{done:?}");
    }

    #[test]
    fn a_source_of_any_color_makes_the_one_that_stays() {
        let mut runner = board(Some(KEEPS_GREEN), |scenario| {
            scenario.add_artifact_from_oracle(P0, "Any Rock", "{T}: Add one mana of any color.");
            scenario.add_land_from_oracle(P0, "Two Colors", "{T}: Add {U} or {G}.");
        });
        let done = main_phase(&mut runner, Phase::PreCombatMain, easy().winning_fast());
        assert_eq!(taps(&done), 5, "{done:?}");
        let pool = &runner.state().players[usize::from(P0.0)].mana_pool;
        assert_eq!(pool.count_color(ManaType::Green), 5);
    }

    #[test]
    fn it_casts_what_it_can_first() {
        let mut runner = board(Some(KEEPS_GREEN), |scenario| {
            scenario
                .add_creature_to_hand(P0, "Bear", 2, 2)
                .with_mana_cost(ManaCost::Cost {
                    generic: 1,
                    shards: vec![ManaCostShard::Green],
                });
        });
        let done = main_phase(&mut runner, Phase::PreCombatMain, easy().winning_fast());
        assert!(matches!(done[0], GameAction::CastSpell { .. }), "{done:?}");
        assert!(taps(&done) >= 1, "{done:?}");
    }

    /// An ability with X could take all of it, and the creature would be small again.
    #[test]
    fn mana_that_a_creature_grows_with_ends_up_in_the_pool() {
        let mut runner = board(Some(KEEPS_GREEN), |scenario| {
            scenario.add_creature_from_oracle(
                P0,
                "Made-up Hoarder",
                1,
                1,
                "Made-up Hoarder gets +2/+2 for each unspent green mana you have.",
            );
            scenario.add_enchantment_from_oracle(
                P0,
                "Charge Engine",
                "{X}: Put X charge counters on this enchantment.",
            );
        });
        let done = main_phase(&mut runner, Phase::PreCombatMain, easy().winning_fast());
        assert_eq!(taps(&done), 3, "{done:?}");
        let pool = &runner.state().players[usize::from(P0.0)].mana_pool;
        assert_eq!(pool.count_color(ManaType::Green), 3);
    }

    #[test]
    fn mana_that_becomes_another_color_waits_for_the_last_main_phase() {
        for (phase, expected) in [(Phase::PreCombatMain, 0), (Phase::PostCombatMain, 4)] {
            let mut runner = board(Some(TURNS_BLUE), |_| {});
            let done = main_phase(&mut runner, phase, easy().winning_fast());
            assert_eq!(taps(&done), expected, "{phase:?}: {done:?}");
        }
    }

    #[test]
    fn an_attacker_is_tapped_after_combat() {
        for (phase, expected) in [(Phase::PreCombatMain, 4), (Phase::PostCombatMain, 5)] {
            let mut runner = board(Some(KEEPS_GREEN), |scenario| {
                scenario.add_creature_from_oracle(P0, "Elf", 1, 1, "{T}: Add {G}.");
                scenario.add_creature_from_oracle(P0, "Great Elf", 4, 4, "{T}: Add {G}.");
            });
            let done = main_phase(&mut runner, phase, easy().winning_fast());
            assert_eq!(taps(&done), expected, "{phase:?}: {done:?}");
        }
    }
}

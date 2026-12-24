//! How an opponent plays the card of a scheduled event.
//!
//! `engine::game::scheduled_events` puts a real card in an opponent's hand, with
//! the mana to cast it. That is a practice tool, not a rule of Magic, and so is
//! this: the opponent casts the card at once and aims it at the player. Whatever
//! the event leaves open is up to the Medium bot, also for an opponent that
//! otherwise does nothing.

use engine::ai_support::{AiDecisionContract, CandidateAction, FilterPipeline};
use engine::game::scheduled_events::{event_of, is_players_commander, mode_reach, Reach, PLAYER};
use engine::types::ability::TargetRef;
use engine::types::actions::{AlternativeCastDecision, GameAction};
use engine::types::card_type::CoreType;
use engine::types::game_state::{CastOfferKind, GameState, StackEntryKind, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::player::PlayerId;
use engine::types::scheduled_event::{EventAim, EventFace, EventStage};

use crate::config::{create_config_for_players, AiConfig, AiDifficulty, Platform};

/// Who answers a decision, and how.
#[derive(Debug, Clone)]
pub enum ScheduledChoice {
    /// No event card asks for it: the seat decides in its own way.
    NotAnEvent,
    /// The event settles the answer.
    Answer(GameAction),
    /// The Medium bot chooses one of these answers, whatever the seat's level.
    OrdinaryBot(AiDecisionContract),
}

/// How the seat that `contract` was issued for answers it, as far as an event
/// card is concerned. Every answer is one of the contract's candidates.
///
/// Only the seat that casts an event answers for it: while the card is cast,
/// while it resolves, and for later triggers of the permanent it became.
/// Activating an ability of that permanent, and what the player's own cards ask,
/// such as "unless you pay", is up to the seat.
pub fn choose_scheduled(state: &GameState, contract: &AiDecisionContract) -> ScheduledChoice {
    if state.scheduled_events.is_empty() || contract.candidates.is_empty() {
        return ScheduledChoice::NotAnEvent;
    }
    let seat = contract.semantic_owner;
    if matches!(state.waiting_for, WaitingFor::Priority { .. }) {
        return cast_dealt_card(state, contract)
            .map_or(ScheduledChoice::NotAnEvent, ScheduledChoice::Answer);
    }
    if let Some(event) = announced_card(state).and_then(|card| EventCast::by(state, seat, card)) {
        return settled_answer(state, contract, &event).map_or_else(
            || ScheduledChoice::OrdinaryBot(open_answers(state, contract)),
            ScheduledChoice::Answer,
        );
    }
    if resolving_card(state).is_some_and(|card| EventCast::by(state, seat, card).is_some()) {
        return ScheduledChoice::OrdinaryBot(open_answers(state, contract));
    }
    ScheduledChoice::NotAnEvent
}

/// The Medium settings for the game that `seat` was made for.
///
/// Without the look ahead for a lethal line: it reads the position, not the
/// answers on offer, so it could settle on a mode that [`open_answers`] left out.
pub(crate) fn medium_settings(seat: &AiConfig) -> AiConfig {
    let platform = if cfg!(target_arch = "wasm32") {
        Platform::Wasm
    } else {
        Platform::Native
    };
    let mut medium = create_config_for_players(AiDifficulty::Medium, platform, seat.player_count);
    medium.play_lookahead = false;
    medium.search.time_budget_ms = seat.search.time_budget_ms;
    medium.execution_mode = seat.execution_mode;
    medium
}

/// An event card and how its event wants it cast.
struct EventCast {
    card: ObjectId,
    aim: EventAim,
    face: EventFace,
    cast: AlternativeCastDecision,
    x: u32,
}

impl EventCast {
    /// The event that `card` was dealt for, if `seat` is the one to cast it.
    fn by(state: &GameState, seat: PlayerId, card: ObjectId) -> Option<Self> {
        let event = event_of(state, card)?;
        match event.stage {
            EventStage::Waiting { .. } => None,
            EventStage::Dealt {
                caster,
                face,
                cast,
                x,
                ..
            }
            | EventStage::Played {
                caster,
                face,
                cast,
                x,
                ..
            } => (caster == seat).then_some(Self {
                card,
                aim: event.aim,
                face,
                cast,
                x,
            }),
        }
    }
}

/// Cast the event card in the seat's hand. If the engine refuses that, or the
/// cast was taken back before, pass: the event waits for the next turn.
fn cast_dealt_card(state: &GameState, contract: &AiDecisionContract) -> Option<GameAction> {
    let dealt = state
        .scheduled_events
        .iter()
        .find_map(|event| match event.stage {
            EventStage::Dealt { caster, card, .. } => {
                (caster == contract.semantic_owner).then_some(card)
            }
            EventStage::Waiting { .. } | EventStage::Played { .. } => None,
        })?;
    let taken_back = state.cancelled_casts.contains(&dealt);
    accepted(state, contract, |action| {
        matches!(action, GameAction::CastSpell { object_id, .. }
            if *object_id == dealt && !taken_back)
    })
    .or_else(|| {
        accepted(state, contract, |action| {
            *action == GameAction::PassPriority
        })
    })
}

/// The card that is being cast, or whose trigger is being put on the stack.
fn announced_card(state: &GameState) -> Option<ObjectId> {
    match &state.waiting_for {
        WaitingFor::ModalFaceChoice { object_id, .. }
        | WaitingFor::AlternativeCastChoice { object_id, .. }
        | WaitingFor::CastingVariantChoice { object_id, .. }
        | WaitingFor::CastOffer {
            kind: CastOfferKind::Adventure { object_id, .. },
            ..
        } => Some(*object_id),
        WaitingFor::TriggerTargetSelection { source_id, .. } => *source_id,
        WaitingFor::AbilityModeChoice {
            source_id,
            is_activated: false,
            ..
        } => Some(*source_id),
        _ => state
            .active_cast_announcement()
            .filter(|cast| cast.activation_ability_index.is_none())
            .map(|cast| cast.object_id),
    }
}

/// The card whose spell or trigger is resolving.
fn resolving_card(state: &GameState) -> Option<ObjectId> {
    let entry = state.resolving_stack_entry.as_ref()?;
    match entry.kind {
        StackEntryKind::Spell { .. } | StackEntryKind::TriggeredAbility { .. } => {
            Some(entry.source_id)
        }
        StackEntryKind::ActivatedAbility { .. }
        | StackEntryKind::KeywordAction { .. }
        | StackEntryKind::CombatDamage { .. } => None,
    }
}

/// The answer the event itself settles, if it does and the engine accepts it.
fn settled_answer(
    state: &GameState,
    contract: &AiDecisionContract,
    event: &EventCast,
) -> Option<GameAction> {
    let exactly = |wanted: GameAction| accepted(state, contract, |action| *action == wanted);
    match &state.waiting_for {
        WaitingFor::CastOffer {
            kind: CastOfferKind::Adventure { .. },
            ..
        } => exactly(GameAction::ChooseAdventureFace {
            creature: event.face == EventFace::Front,
        }),
        WaitingFor::ModalFaceChoice { .. } => exactly(GameAction::ChooseModalFace {
            back_face: event.face == EventFace::Other,
        }),
        // Then the other way: the bot has a rule for Evoke that doesn't check
        // whether the engine accepts its answer.
        WaitingFor::AlternativeCastChoice { .. } => {
            exactly(GameAction::ChooseAlternativeCast { choice: event.cast }).or_else(|| {
                accepted(state, contract, |action| {
                    matches!(action, GameAction::ChooseAlternativeCast { .. })
                })
            })
        }
        // The highest X up to the event's.
        WaitingFor::ChooseXValue { min, max, .. } => (*min..=event.x.min(*max))
            .rev()
            .find_map(|value| exactly(GameAction::ChooseX { value })),
        WaitingFor::ModeChoice { .. } => every_mode(state, contract, event),
        WaitingFor::TargetSelection { .. } | WaitingFor::TriggerTargetSelection { .. } => {
            best_target(state, contract, event)
        }
        _ => None,
    }
}

/// The first wanted answer that the engine accepts. The contract can list one
/// that is refused, such as an X that makes the spell illegal. The seat would
/// give it again on every retry, and the game would stop there.
fn accepted(
    state: &GameState,
    contract: &AiDecisionContract,
    is_wanted: impl Fn(&GameAction) -> bool,
) -> Option<GameAction> {
    let legality = FilterPipeline::default_pipeline();
    contract
        .candidates
        .iter()
        .filter(|candidate| is_wanted(&candidate.action))
        .find(|candidate| legality.accepts(state, candidate))
        .map(|candidate| candidate.action.clone())
}

/// All modes at once, if the card allows it and none of them has a target.
fn every_mode(
    state: &GameState,
    contract: &AiDecisionContract,
    event: &EventCast,
) -> Option<GameAction> {
    let reach = mode_reach(state, event.card);
    if reach.is_empty() || reach.iter().any(|reach| *reach != Reach::Untargeted) {
        return None;
    }
    accepted(state, contract, |action| {
        matches!(action, GameAction::SelectModes { indices }
            if (0..reach.len()).all(|mode| indices.contains(&mode)))
    })
}

/// How much a target is worth to an event, from the least to the most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum TargetWorth {
    /// The caster, something of its own, or an ability on the stack, which is no
    /// object.
    Own,
    /// Another opponent, or something of theirs.
    Bystander,
    Player,
    PlayersLand,
    /// By mana value.
    PlayersNonland(u32),
    /// Only for an event about the commander.
    PlayersCommander,
}

impl TargetWorth {
    fn of(state: &GameState, target: &TargetRef, aim: EventAim, caster: PlayerId) -> Self {
        let (controller, object) = match target {
            TargetRef::Player(player) => (*player, None),
            TargetRef::Object(id) => match state.objects.get(id) {
                Some(object) => (object.controller, Some(object)),
                None => return Self::Own,
            },
        };
        if aim == EventAim::Commander
            && object.is_some_and(|object| is_players_commander(state, &object.id))
        {
            return Self::PlayersCommander;
        }
        if controller == caster {
            return Self::Own;
        }
        if controller != PLAYER {
            return Self::Bystander;
        }
        match object {
            None => Self::Player,
            Some(object) if object.card_types.core_types.contains(&CoreType::Land) => {
                Self::PlayersLand
            }
            Some(object) => Self::PlayersNonland(object.effective_mana_value()),
        }
    }
}

/// The target worth the most to the event, and none if there is a choice between
/// none and the caster's own things. `None` if one of those has to be taken.
fn best_target(
    state: &GameState,
    contract: &AiDecisionContract,
    event: &EventCast,
) -> Option<GameAction> {
    let worth = |action: &GameAction| match action {
        GameAction::ChooseTarget {
            target: Some(target),
        } => Some(TargetWorth::of(
            state,
            target,
            event.aim,
            contract.semantic_owner,
        )),
        _ => None,
    };
    let mut targets: Vec<_> = contract
        .candidates
        .iter()
        .filter_map(|candidate| Some((worth(&candidate.action)?, candidate)))
        .filter(|(worth, _)| *worth > TargetWorth::Own)
        .collect();
    targets.sort_by_key(|(worth, _)| *worth);
    let legality = FilterPipeline::default_pipeline();
    targets
        .into_iter()
        .rev()
        .find(|(_, candidate)| legality.accepts(state, candidate))
        .map(|(_, candidate)| candidate.action.clone())
        .or_else(|| {
            accepted(state, contract, |action| {
                matches!(action, GameAction::ChooseTarget { target: None })
            })
        })
}

/// What an event leaves to the Medium bot: useful modes, and answers that go
/// through with the spell. Taking the spell back, or choosing none of its modes,
/// stays only if the engine accepts nothing else: without any answer the game
/// would stop, while an event that was not cast simply comes a turn later.
fn open_answers(state: &GameState, contract: &AiDecisionContract) -> AiDecisionContract {
    let goes_through = |candidate: &CandidateAction| match &candidate.action {
        GameAction::CancelCast => false,
        GameAction::SelectModes { indices } => !indices.is_empty(),
        _ => true,
    };
    let mut open = contract.clone();
    if let WaitingFor::ModeChoice { pending_cast, .. } = &state.waiting_for {
        retain_useful_modes(state, pending_cast.object_id, &mut open.candidates);
    }
    let legality = FilterPipeline::default_pipeline();
    if open
        .candidates
        .iter()
        .any(|candidate| goes_through(candidate) && legality.accepts(state, candidate))
    {
        open.candidates.retain(goes_through);
    }
    open
}

/// Drop the choices with more modes that can't hit what the event of `card` is
/// aimed at than the card forces, usually none. An event about the commander
/// also needs a mode that can hit it, if the card has one.
fn retain_useful_modes(state: &GameState, card: ObjectId, candidates: &mut Vec<CandidateAction>) {
    let reach = mode_reach(state, card);
    let modes = |candidate: &CandidateAction, wanted: Reach| match &candidate.action {
        GameAction::SelectModes { indices } => Some(
            indices
                .iter()
                .filter(|mode| reach.get(**mode) == Some(&wanted))
                .count(),
        ),
        _ => None,
    };
    let is_about_the_commander =
        event_of(state, card).is_some_and(|event| event.aim == EventAim::Commander);
    if is_about_the_commander && reach.contains(&Reach::Hits) {
        candidates.retain(|candidate| modes(candidate, Reach::Hits) != Some(0));
    }
    let fewest = candidates
        .iter()
        .filter_map(|candidate| modes(candidate, Reach::Misses))
        .min();
    candidates.retain(|candidate| {
        modes(candidate, Reach::Misses).is_none_or(|misses| Some(misses) == fewest)
    });
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use engine::ai_support::AiDecisionContract;
    use engine::database::card_db::CardDatabase;
    use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
    use engine::game::scenario_db::GameScenarioDbExt;
    use engine::game::scheduled_events::resolve_events;
    use engine::types::ability::TargetRef;
    use engine::types::actions::GameAction;
    use engine::types::card_type::CoreType;
    use engine::types::format::FormatConfig;
    use engine::types::game_state::{
        CastPaymentMode, GameState, ReplacementChoiceKind, WaitingFor,
    };
    use engine::types::identifiers::ObjectId;
    use engine::types::mana::ManaColor;
    use engine::types::phase::Phase;
    use engine::types::player::PlayerId;
    use engine::types::scheduled_event::{EventAim, EventStage, ScheduledEventRequest};
    use engine::types::zones::Zone;
    use rand::rngs::SmallRng;
    use rand::SeedableRng;

    use super::{choose_scheduled, ScheduledChoice, TargetWorth};
    use crate::auto_play::{run_ai_actions_bounded_headless, AiActionsStop};
    use crate::config::{
        create_config, AiConfig, AiDifficulty, Platform, ACCEPTED_DIFFICULTY_LABELS,
    };
    use crate::search::choose_action;
    use crate::session::AiSession;
    use crate::test_support::shared_integration_card_db;

    const SEED: u64 = 7;

    fn db() -> &'static CardDatabase {
        shared_integration_card_db()
    }

    /// Without wall-clock limits, so that the bot chooses the same on any machine.
    fn config(difficulty: AiDifficulty) -> AiConfig {
        create_config(difficulty, Platform::Native).into_measurement(SEED)
    }

    /// The player's main phase, with cards to draw for both.
    fn table() -> GameScenario {
        let mut scenario = GameScenario::new_with_format(FormatConfig::commander(), 2, 42);
        scenario.at_phase(Phase::PreCombatMain);
        for player in [P0, P1] {
            scenario.with_library_top(player, &["Filler"; 12]);
        }
        scenario
    }

    fn lands(scenario: &mut GameScenario, player: PlayerId, color: ManaColor, count: usize) {
        for _ in 0..count {
            scenario.add_basic_land(player, color);
        }
    }

    fn permanent(scenario: &mut GameScenario, player: PlayerId, card: &str) -> ObjectId {
        scenario.add_real_card(player, card, Zone::Battlefield, db())
    }

    /// The board on the player's turn `after_turn`, with `card` to come right after it.
    fn start(scenario: GameScenario, after_turn: u32, card: &str, aim: EventAim) -> GameRunner {
        let mut runner = scenario.build();
        let request = ScheduledEventRequest {
            after_turn,
            card: card.to_string(),
            aim,
        };
        let state = runner.state_mut();
        state.players[0].turns_taken = after_turn;
        state.scheduled_events = resolve_events(db(), &[request]).into_iter().collect();
        assert_eq!(state.scheduled_events.len(), 1, "{card} is in the fixture");
        runner
    }

    /// Play on until `done`, looking after every action. The opponent is the do-nothing bot;
    /// the player passes, declares nothing and leaves a commander where it went.
    fn play_until(runner: &mut GameRunner, done: impl Fn(&GameState) -> bool) {
        let bots = HashSet::from([P1]);
        let configs = HashMap::from([(P1, config(AiDifficulty::Passive))]);
        let session = AiSession::arc_from_game(runner.state());
        let mut rng = SmallRng::seed_from_u64(SEED);
        for _ in 0..400 {
            if done(runner.state()) {
                return;
            }
            let run = run_ai_actions_bounded_headless(
                runner.state_mut(),
                &bots,
                &configs,
                &mut rng,
                &session,
                1,
            );
            match run.stop {
                AiActionsStop::ActionBudgetReached { .. } => continue,
                AiActionsStop::NoEligibleAiActor if !run.is_empty() => continue,
                AiActionsStop::NoEligibleAiActor => {}
                stop => panic!(
                    "the opponent is stuck: {stop:?} at {:?}",
                    runner.state().waiting_for
                ),
            }
            let action = match &runner.state().waiting_for {
                WaitingFor::Priority { .. } => GameAction::PassPriority,
                WaitingFor::DeclareAttackers { .. } => GameAction::DeclareAttackers {
                    attacks: Vec::new(),
                    bands: Vec::new(),
                },
                WaitingFor::DeclareBlockers { .. } => GameAction::DeclareBlockers {
                    assignments: Vec::new(),
                },
                WaitingFor::ScryChoice { cards, .. } => GameAction::SelectCards {
                    cards: cards.clone(),
                },
                WaitingFor::CommanderZoneChoice { .. }
                | WaitingFor::OptionalEffectChoice { .. } => {
                    GameAction::DecideOptionalEffect { accept: false }
                }
                WaitingFor::ReplacementChoice {
                    kind: ReplacementChoiceKind::OptionalBranch,
                    ..
                } => GameAction::ChooseReplacement { index: 1 },
                other => panic!("the player has no answer to {other:?}"),
            };
            runner.act(action).expect("the player's answer is legal");
        }
        panic!("never got there: {:?}", runner.state().waiting_for);
    }

    fn event_stage(state: &GameState) -> &EventStage {
        &state.scheduled_events[0].stage
    }

    /// Play on to the moment the player can respond to the event, and return its card.
    fn to_the_response(runner: &mut GameRunner) -> ObjectId {
        play_until(runner, |state| {
            !state.stack.is_empty() && state.waiting_for == WaitingFor::Priority { player: P0 }
        });
        let state = runner.state();
        assert_eq!(state.active_player, P1);
        match event_stage(state) {
            EventStage::Played { card, .. } => {
                assert!(state.stack.iter().any(|entry| entry.source_id == *card));
                *card
            }
            other => panic!("the event is not on the stack: {other:?}"),
        }
    }

    /// Play on until the event and all that came of it is over.
    fn let_it_resolve(runner: &mut GameRunner) {
        play_until(runner, |state| {
            matches!(event_stage(state), EventStage::Played { .. })
                && state.stack.is_empty()
                && matches!(state.waiting_for, WaitingFor::Priority { .. })
        });
        assert_eq!(runner.state().active_player, P1);
    }

    fn zone(runner: &GameRunner, id: ObjectId) -> Zone {
        runner.state().objects[&id].zone
    }

    fn zones<const N: usize>(runner: &GameRunner, ids: [ObjectId; N]) -> [Zone; N] {
        ids.map(|id| zone(runner, id))
    }

    fn floating_mana(runner: &GameRunner) -> usize {
        runner.state().players[1].mana_pool.units().count()
    }

    fn untapped_lands(runner: &GameRunner, player: PlayerId) -> usize {
        runner
            .state()
            .objects
            .values()
            .filter(|object| {
                object.zone == Zone::Battlefield
                    && object.controller == player
                    && object.card_types.core_types.contains(&CoreType::Land)
                    && !object.tapped
            })
            .count()
    }

    fn choice(state: &GameState, seat: PlayerId) -> ScheduledChoice {
        choose_scheduled(state, &AiDecisionContract::issue(state, seat))
    }

    #[test]
    fn it_casts_the_event_before_its_land() {
        let mut scenario = table();
        let bears = permanent(&mut scenario, P0, "Grizzly Bears");
        lands(&mut scenario, P1, ManaColor::White, 5);
        let land = scenario.add_land_to_hand(P1, "Plains").as_basic().id();
        let mut runner = start(scenario, 1, "Wrath of God", EventAim::BestTarget);

        let wrath = to_the_response(&mut runner);
        assert_eq!(runner.state().objects[&wrath].name, "Wrath of God");
        assert_eq!(zone(&runner, land), Zone::Hand);
        assert_eq!(floating_mana(&runner), 0);
        assert_eq!(untapped_lands(&runner, P1), 5);

        let_it_resolve(&mut runner);
        assert_eq!(
            zones(&runner, [bears, wrath]),
            [Zone::Graveyard, Zone::Graveyard]
        );
        play_until(&mut runner, |state| state.active_player == P0);
        assert_eq!(
            zone(&runner, land),
            Zone::Battlefield,
            "the land comes after it"
        );
    }

    #[test]
    fn the_player_can_respond() {
        let mut scenario = table();
        let bears = permanent(&mut scenario, P0, "Grizzly Bears");
        lands(&mut scenario, P0, ManaColor::Green, 2);
        let intervention = scenario.add_real_card(P0, "Heroic Intervention", Zone::Hand, db());
        let mut runner = start(scenario, 1, "Wrath of God", EventAim::BestTarget);

        let wrath = to_the_response(&mut runner);
        runner.cast(intervention).commit();
        let_it_resolve(&mut runner);
        assert_eq!(
            zones(&runner, [intervention, wrath, bears]),
            [Zone::Graveyard, Zone::Graveyard, Zone::Battlefield]
        );
    }

    #[test]
    fn it_does_not_pay_for_mana_leak() {
        let mut scenario = table();
        let bears = permanent(&mut scenario, P0, "Grizzly Bears");
        lands(&mut scenario, P0, ManaColor::Blue, 2);
        lands(&mut scenario, P1, ManaColor::White, 7);
        let leak = scenario.add_real_card(P0, "Mana Leak", Zone::Hand, db());
        let mut runner = start(scenario, 1, "Wrath of God", EventAim::BestTarget);

        let wrath = to_the_response(&mut runner);
        runner.cast(leak).target_object(wrath).commit();
        play_until(&mut runner, |state| {
            matches!(
                state.waiting_for,
                WaitingFor::UnlessPayment { player: P1, .. }
            )
        });
        let_it_resolve(&mut runner);
        assert_eq!(
            zones(&runner, [wrath, bears]),
            [Zone::Graveyard, Zone::Battlefield]
        );
        assert_eq!(untapped_lands(&runner, P1), 7);
    }

    #[test]
    fn it_removes_the_commander() {
        let mut scenario = table();
        let captain = scenario.add_creature(P0, "Captain", 2, 2).commander().id();
        let arbor = permanent(&mut scenario, P0, "Dryad Arbor");
        let dreadmaw = permanent(&mut scenario, P0, "Colossal Dreadmaw");
        let mut runner = start(scenario, 1, "Swords to Plowshares", EventAim::Commander);

        let_it_resolve(&mut runner);
        assert_eq!(
            zones(&runner, [captain, arbor, dreadmaw]),
            [Zone::Exile, Zone::Battlefield, Zone::Battlefield]
        );
    }

    /// The opponent's own Gilded Lotus costs the most, but it is not the player's.
    #[test]
    fn it_takes_the_most_expensive_target() {
        let mut scenario = table();
        let ring = permanent(&mut scenario, P0, "Sol Ring");
        let tithe = permanent(&mut scenario, P0, "Smothering Tithe");
        let clamp = permanent(&mut scenario, P0, "Skullclamp");
        let lotus = permanent(&mut scenario, P1, "Gilded Lotus");
        let mut runner = start(scenario, 1, "Naturalize", EventAim::BestTarget);

        let_it_resolve(&mut runner);
        assert_eq!(
            zones(&runner, [ring, tithe, clamp, lotus]),
            [
                Zone::Battlefield,
                Zone::Graveyard,
                Zone::Battlefield,
                Zone::Battlefield
            ]
        );
    }

    /// Relic Crush: "Destroy target artifact or enchantment and up to one other target
    /// artifact or enchantment."
    #[test]
    fn an_optional_target_is_never_its_own() {
        let crush = |players: &[&str]| {
            let mut scenario = table();
            let hit: Vec<_> = players
                .iter()
                .map(|card| permanent(&mut scenario, P0, card))
                .collect();
            let lotus = permanent(&mut scenario, P1, "Gilded Lotus");
            let mut runner = start(scenario, 1, "Relic Crush", EventAim::BestTarget);
            let_it_resolve(&mut runner);
            for id in hit {
                assert_eq!(zone(&runner, id), Zone::Graveyard);
            }
            zone(&runner, lotus)
        };
        assert_eq!(crush(&["Sol Ring"]), Zone::Battlefield);
        assert_eq!(crush(&["Sol Ring", "Skullclamp"]), Zone::Battlefield);
    }

    /// Seven Islands make both ways to cast it possible.
    #[test]
    fn overload_unless_the_commander_is_meant() {
        let rift = |aim: EventAim| {
            let mut scenario = table();
            let captain = scenario.add_creature(P0, "Captain", 2, 2).commander().id();
            let dreadmaw = permanent(&mut scenario, P0, "Colossal Dreadmaw");
            let ring = permanent(&mut scenario, P0, "Sol Ring");
            let forest = scenario.add_basic_land(P0, ManaColor::Green);
            lands(&mut scenario, P1, ManaColor::Blue, 7);
            let mut runner = start(scenario, 1, "Cyclonic Rift", aim);
            let_it_resolve(&mut runner);
            assert_eq!(untapped_lands(&runner, P1), 7);
            zones(&runner, [captain, dreadmaw, ring, forest]).map(|zone| zone == Zone::Battlefield)
        };
        assert_eq!(rift(EventAim::BestTarget), [false, false, false, true]);
        assert_eq!(rift(EventAim::Commander), [false, true, true, true]);
    }

    /// The opponent could pay for a larger X with its own Swamps.
    #[test]
    fn x_follows_the_turn() {
        let sweep = |card: &str, after_turn: u32, toughness: [i32; 2]| {
            let mut scenario = table();
            let creatures =
                toughness.map(|toughness| scenario.add_creature(P0, "Wall", 0, toughness).id());
            lands(&mut scenario, P1, ManaColor::Black, 9);
            let mut runner = start(scenario, after_turn, card, EventAim::BestTarget);
            let_it_resolve(&mut runner);
            assert_eq!(untapped_lands(&runner, P1), 9);
            (zones(&runner, creatures), runner.life(P1))
        };
        let (zones, _) = sweep("The Meathook Massacre", 6, [4, 5]);
        assert_eq!(zones, [Zone::Graveyard, Zone::Battlefield], "X is 4");
        let (zones, life) = sweep("Toxic Deluge", 5, [5, 6]);
        assert_eq!(zones, [Zone::Graveyard, Zone::Battlefield], "X is 5");
        assert_eq!(life, 35, "X is paid in life");
    }

    /// Play on to the choice of X, where the engine lists `x` but refuses it.
    fn to_an_x_that_is_refused(runner: &mut GameRunner, x: u32) {
        play_until(runner, |state| {
            matches!(state.waiting_for, WaitingFor::ChooseXValue { .. })
        });
        let state = runner.state();
        assert!(
            matches!(event_stage(state), EventStage::Dealt { x: dealt, .. } if *dealt == x),
            "the event asks for {x}: {:?}",
            event_stage(state)
        );
        let refused = GameAction::ChooseX { value: x };
        assert!(AiDecisionContract::issue(state, P1).contains_action(state, &refused));
        GameRunner::from_state(state.clone())
            .act(refused)
            .expect_err("the engine refuses it");
    }

    /// Void Winnower: "Your opponents can't cast spells with even mana values." With X = 4 the
    /// mana value of The Meathook Massacre is 6. Rats' Feast: "Exile X target cards from a
    /// single graveyard." There are three cards, but not in one graveyard.
    #[test]
    fn it_takes_the_next_lower_x_when_the_engine_refuses_one() {
        let mut scenario = table();
        permanent(&mut scenario, P0, "Void Winnower");
        let walls = [3, 4].map(|toughness| scenario.add_creature(P0, "Wall", 0, toughness).id());
        let mut runner = start(scenario, 6, "The Meathook Massacre", EventAim::BestTarget);
        to_an_x_that_is_refused(&mut runner, 4);
        let_it_resolve(&mut runner);
        assert_eq!(
            zones(&runner, walls),
            [Zone::Graveyard, Zone::Battlefield],
            "X is 3"
        );
        assert_eq!(floating_mana(&runner), 0);

        let mut scenario = table();
        let buried = [P0, P0, P1]
            .map(|player| scenario.add_real_card(player, "Grizzly Bears", Zone::Graveyard, db()));
        let mut runner = start(scenario, 4, "Rats' Feast", EventAim::BestTarget);
        to_an_x_that_is_refused(&mut runner, 3);
        let_it_resolve(&mut runner);
        assert_eq!(
            zones(&runner, buried),
            [Zone::Exile, Zone::Exile, Zone::Graveyard],
            "X is 2"
        );
    }

    #[test]
    fn an_ability_on_the_stack_is_worth_the_least() {
        let runner = table().build();
        let ability = ObjectId(u64::MAX);
        assert!(!runner.state().objects.contains_key(&ability));
        let worth = TargetWorth::of(
            runner.state(),
            &TargetRef::Object(ability),
            EventAim::BestTarget,
            P1,
        );
        assert_eq!(worth, TargetWorth::Own);
    }

    /// Manic Vandal: "When this creature enters, destroy target artifact." Fiend Hunter: "When
    /// this creature enters, you may exile another target creature." The do-nothing opponent
    /// says no to every other "you may".
    #[test]
    fn an_event_creature_uses_its_enter_ability() {
        let enter = |card: &str| {
            let mut scenario = table();
            let targets = [
                "Sol Ring",
                "Thran Dynamo",
                "Grizzly Bears",
                "Colossal Dreadmaw",
            ]
            .map(|card| permanent(&mut scenario, P0, card));
            permanent(&mut scenario, P1, "Gilded Lotus");
            let mut runner = start(scenario, 1, card, EventAim::BestTarget);
            let_it_resolve(&mut runner);
            let EventStage::Played { card, .. } = *event_stage(runner.state()) else {
                unreachable!("it was played");
            };
            assert_eq!(zone(&runner, card), Zone::Battlefield);
            zones(&runner, targets)
        };
        use Zone::{Battlefield, Exile, Graveyard};
        assert_eq!(
            enter("Manic Vandal"),
            [Battlefield, Graveyard, Battlefield, Battlefield]
        );
        assert_eq!(
            enter("Fiend Hunter"),
            [Battlefield, Battlefield, Battlefield, Exile]
        );
    }

    #[test]
    fn a_fizzled_event_is_over() {
        let mut scenario = table();
        let seer = permanent(&mut scenario, P0, "Viscera Seer");
        let goblin = scenario.add_creature(P0, "Goblin", 1, 1).id();
        let mut runner = start(scenario, 1, "Path to Exile", EventAim::BestTarget);

        let path = to_the_response(&mut runner);
        for action in [
            GameAction::ActivateAbility {
                source_id: seer,
                ability_index: 0,
                payment_mode: CastPaymentMode::Auto,
            },
            GameAction::SelectCards { cards: vec![seer] },
        ] {
            runner.act(action).expect("the Seer sacrifices itself");
        }
        let_it_resolve(&mut runner);
        assert_eq!(
            zones(&runner, [seer, path, goblin]),
            [Zone::Graveyard, Zone::Graveyard, Zone::Battlefield]
        );

        let played = event_stage(runner.state()).clone();
        play_until(&mut runner, |state| {
            assert_eq!(event_stage(state), &played, "it doesn't come back");
            state.players[0].turns_taken == 4
        });
        assert_eq!(zone(&runner, goblin), Zone::Battlefield);
    }

    /// Farewell: "Choose one or more", and none of its modes has a target.
    #[test]
    fn it_takes_every_mode_that_needs_no_target() {
        let mut scenario = table();
        let permanents = ["Sol Ring", "Grizzly Bears", "Smothering Tithe"]
            .map(|card| permanent(&mut scenario, P0, card));
        let buried = scenario.add_real_card(P0, "Colossal Dreadmaw", Zone::Graveyard, db());
        let mut runner = start(scenario, 1, "Farewell", EventAim::BestTarget);

        let_it_resolve(&mut runner);
        assert_eq!(zones(&runner, permanents), [Zone::Exile; 3]);
        assert_eq!(zone(&runner, buried), Zone::Exile);
    }

    /// The game at the choice of the event's modes, the choices the engine offers and those the
    /// Medium bot may take. The commander shares the player's side with a Colossal Dreadmaw;
    /// the opponent has Grizzly Bears.
    fn at_the_modes(card: &str, aim: EventAim) -> (GameRunner, Vec<Vec<usize>>, Vec<Vec<usize>>) {
        let mut scenario = table();
        scenario.with_life(P0, 4);
        scenario.add_creature(P0, "Captain", 2, 2).commander();
        permanent(&mut scenario, P0, "Colossal Dreadmaw");
        permanent(&mut scenario, P1, "Grizzly Bears");
        let mut runner = start(scenario, 1, card, aim);
        play_until(&mut runner, |state| {
            matches!(state.waiting_for, WaitingFor::ModeChoice { .. })
        });

        let modes = |contract: &AiDecisionContract| {
            contract
                .candidates
                .iter()
                .filter_map(|candidate| match &candidate.action {
                    GameAction::SelectModes { indices } => Some(indices.clone()),
                    _ => None,
                })
                .collect()
        };
        let state = runner.state();
        let issued = AiDecisionContract::issue(state, P1);
        let ScheduledChoice::OrdinaryBot(open) = choose_scheduled(state, &issued) else {
            panic!("the bot chooses the modes of {card}");
        };
        assert!(issued.contains_action(state, &GameAction::CancelCast));
        assert!(!open.contains_action(state, &GameAction::CancelCast));
        let (issued, open) = (modes(&issued), modes(&open));
        (runner, issued, open)
    }

    /// Dromoka's Command, "choose two": prevent a spell's damage, a player sacrifices an
    /// enchantment, a counter for a creature, or a fight. Boros Charm: 4 damage to a player,
    /// indestructible, or double strike for a creature. A mode for a player can't target the
    /// commander, also where it is lethal, as the first of Boros Charm is here.
    #[test]
    fn it_never_chooses_a_mode_that_misses() {
        let (_, issued, open) = at_the_modes("Dromoka's Command", EventAim::Commander);
        assert_eq!(issued, [[1, 2], [1, 3], [2, 3]]);
        assert_eq!(open, [[2, 3]]);

        let (mut runner, issued, _) = at_the_modes("Boros Charm", EventAim::Commander);
        assert_eq!(issued, [[0], [1], [2]]);
        let_it_resolve(&mut runner);
        assert_eq!(runner.life(P0), 4);
    }

    /// Cryptic Command, "choose two": counter a spell, return a permanent to its owner's hand,
    /// tap the creatures, or draw a card.
    #[test]
    fn an_event_for_the_commander_takes_a_mode_that_hits_it() {
        for (card, expected) in [
            ("Izzet Charm", vec![vec![1]]),
            ("Cryptic Command", vec![vec![1, 2], vec![1, 3]]),
        ] {
            let (mut runner, _, open) = at_the_modes(card, EventAim::Commander);
            assert_eq!(open, expected, "{card}");
            for seed in 0..5 {
                let config =
                    create_config(AiDifficulty::Passive, Platform::Native).into_measurement(seed);
                let mut rng = SmallRng::seed_from_u64(seed);
                let answer = choose_action(runner.state(), P1, &config, &mut rng);
                assert!(
                    matches!(&answer, Some(GameAction::SelectModes { indices }) if indices.contains(&1)),
                    "{card}, seed {seed}: {answer:?}"
                );
            }

            let_it_resolve(&mut runner);
            let left = runner.battlefield_names();
            let is_left = |name: &str| left.iter().any(|other| other == name);
            assert!(!is_left("Captain"), "{card}: {left:?}");
            assert!(is_left("Colossal Dreadmaw"), "{card}: {left:?}");
        }
    }

    /// Season of Loss: "Choose up to five {P} worth of modes."
    #[test]
    fn it_does_not_choose_no_mode_at_all() {
        let (_, issued, open) = at_the_modes("Season of Loss", EventAim::BestTarget);
        assert!(issued.contains(&Vec::new()));
        assert!(!open.contains(&Vec::new()));
        assert_eq!(open.len(), issued.len() - 1, "every other choice stays");
    }

    /// Stomp and Malice are the other half of their cards. The Mountains make both halves of
    /// Bonecrusher Giant possible.
    #[test]
    fn it_casts_the_face_of_the_event() {
        let cast = |card: &str, aim: EventAim| {
            let mut scenario = table();
            let captain = scenario.add_creature(P0, "Captain", 2, 2).commander().id();
            lands(&mut scenario, P1, ManaColor::Red, 3);
            let mut runner = start(scenario, 1, card, aim);
            let_it_resolve(&mut runner);
            assert_eq!(untapped_lands(&runner, P1), 3);
            let EventStage::Played { card, .. } = *event_stage(runner.state()) else {
                unreachable!("it was played");
            };
            zones(&runner, [captain, card])
        };
        assert_eq!(
            cast("Bonecrusher Giant", EventAim::BestTarget),
            [Zone::Battlefield, Zone::Battlefield]
        );
        assert_eq!(
            cast("Bonecrusher Giant", EventAim::Commander),
            [Zone::Graveyard, Zone::Exile]
        );
        assert_eq!(
            cast("Spite", EventAim::Commander),
            [Zone::Graveyard, Zone::Graveyard]
        );
    }

    /// At the opponent's first priority with the card in hand.
    #[test]
    fn every_level_casts_it_unless_the_cast_is_refused_or_was_taken_back() {
        let mut scenario = table();
        permanent(&mut scenario, P0, "Grizzly Bears");
        scenario.add_land_to_hand(P1, "Plains").as_basic();
        let mut runner = start(scenario, 1, "Wrath of God", EventAim::BestTarget);
        play_until(&mut runner, |state| {
            matches!(event_stage(state), EventStage::Dealt { .. })
        });
        let mut state = runner.state().clone();
        let EventStage::Dealt { card, .. } = *event_stage(&state) else {
            unreachable!("just checked");
        };

        for label in ACCEPTED_DIFFICULTY_LABELS {
            let config = config(AiDifficulty::from_label(label));
            let answer = choose_action(&state, P1, &config, &mut SmallRng::seed_from_u64(SEED));
            assert!(
                matches!(answer, Some(GameAction::CastSpell { object_id, .. }) if object_id == card),
                "{label}: {answer:?}"
            );
        }
        assert!(matches!(choice(&state, P0), ScheduledChoice::NotAnEvent));

        let mut without_mana = state.clone();
        without_mana.players[1].mana_pool.clear();
        state.cancelled_casts.push(card);
        for state in [&without_mana, &state] {
            assert!(matches!(
                choice(state, P1),
                ScheduledChoice::Answer(GameAction::PassPriority)
            ));
        }
    }
}

//! Plays printed cards through the public action path, for the tests of the cards in the five
//! Commander decks (`deck_cards_*`).
//!
//! [`Table`] sets up a board of fixture cards. [`Answers`] holds what the player wants: every
//! prompt is answered from it, and each is recorded in [`Answers::asked`], so a test can say what
//! was asked. A refused action, an unexpected prompt or an endless loop fails the test.

use std::collections::BTreeMap;

use engine::ai_support::{legal_actions, legal_actions_full};
use engine::database::card_db::CardDatabase;
use engine::game::layers::flush_layers;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario};
use engine::game::scenario_db::GameScenarioDbExt;
use engine::types::ability::{ChoiceType, TargetRef};
use engine::types::actions::{AlternativeCastDecision, CastChoice, GameAction};
use engine::types::game_state::{
    CastOfferKind, CastPaymentMode, ManaChoice, ManaChoicePrompt, PersistedGameState,
    PersistedRestoreFinalization, WaitingFor,
};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

fn db() -> &'static CardDatabase {
    super::shared_card_db().expect("the committed integration fixture loads")
}

/// A board of printed cards, before the game starts.
pub struct Table {
    pub scenario: GameScenario,
}

impl Table {
    /// A game of `players` in the first main phase of player 0.
    pub fn new(players: u8) -> Self {
        let mut scenario = GameScenario::new_n_player(players, 42);
        scenario.at_phase(Phase::PreCombatMain);
        Table { scenario }
    }
    pub fn add(&mut self, player: PlayerId, name: &str, zone: Zone) -> ObjectId {
        self.scenario.add_real_card(player, name, zone, db())
    }
    pub fn battlefield(&mut self, player: PlayerId, name: &str) -> ObjectId {
        self.add(player, name, Zone::Battlefield)
    }
    pub fn hand(&mut self, player: PlayerId, name: &str) -> ObjectId {
        self.add(player, name, Zone::Hand)
    }
    /// Library cards, top first.
    pub fn library(&mut self, player: PlayerId, names: &[&str]) -> Vec<ObjectId> {
        names
            .iter()
            .map(|name| self.add(player, name, Zone::Library))
            .collect()
    }
    pub fn mana(&mut self, player: PlayerId, mana: &[(ManaType, usize)]) {
        let units = mana
            .iter()
            .flat_map(|&(kind, count)| std::iter::repeat_n(kind, count))
            .map(|kind| ManaUnit::new(kind, ObjectId(0), false, vec![]))
            .collect();
        self.scenario.with_mana_pool(player, units);
    }
    pub fn start(self) -> GameRunner {
        let mut runner = self.scenario.build();
        // As in a game that is started with decks; a scenario leaves it empty.
        runner.state_mut().all_creature_types = db().creature_type_vocabulary().to_vec();
        flush_layers(runner.state_mut());
        runner
    }
}

/// One prompt that was answered: what it was, who was asked, and the objects it offered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub prompt: &'static str,
    pub player: PlayerId,
    pub offered: Vec<ObjectId>,
}

/// How the player answers prompts.
#[derive(Default)]
pub struct Answers {
    /// Wanted targets, one per slot. A slot that none of them fits is declined if it is optional.
    pub targets: Vec<TargetRef>,
    pub x: u32,
    /// The modes to choose, by their place on the card.
    pub modes: Vec<usize>,
    /// Cast it for its alternative cost: overload.
    pub alternative: bool,
    /// "You may": take it. "Unless they pay", and an optional extra cost: pay.
    pub accept: bool,
    /// Cards to take from a search, a look or a choice in a zone, or to pay a cost with.
    pub picks: Vec<ObjectId>,
    /// Which of several replacement effects applies first.
    pub replacement: usize,
    /// Colours for mana of any colour, in order.
    pub mana: Vec<ManaType>,
    /// The player to choose where a player is chosen.
    pub player: Option<PlayerId>,
    /// Play the back face of a modal double-faced card.
    pub back_face: bool,
    pub asked: Vec<Asked>,
}

impl Answers {
    pub fn targeting(targets: &[ObjectId]) -> Self {
        Answers {
            targets: targets.iter().copied().map(TargetRef::Object).collect(),
            ..Default::default()
        }
    }
    pub fn picking(picks: &[ObjectId]) -> Self {
        Answers {
            picks: picks.to_vec(),
            ..Default::default()
        }
    }
    pub fn yes() -> Self {
        Answers {
            accept: true,
            ..Default::default()
        }
    }
    /// How often a prompt of this kind was answered.
    pub fn count(&self, prompt: &str) -> usize {
        self.asked
            .iter()
            .filter(|asked| asked.prompt == prompt)
            .count()
    }

    fn cards(&self, offered: &[ObjectId], limit: usize) -> GameAction {
        GameAction::SelectCards {
            cards: self
                .picks
                .iter()
                .copied()
                .filter(|card| offered.contains(card))
                .take(limit)
                .collect(),
        }
    }

    fn colour(&mut self, options: &[ManaType]) -> ManaType {
        assert!(!self.mana.is_empty(), "no colour wanted, of {options:?}");
        let wanted = self.mana.remove(0);
        assert!(
            options.contains(&wanted),
            "{wanted:?} is not in {options:?}"
        );
        wanted
    }

    /// The answer to the current prompt, or `None` where the game waits for a play.
    fn answer(&mut self, runner: &GameRunner) -> Option<GameAction> {
        let state = runner.state();
        let mut offered = Vec::new();
        let action = match &state.waiting_for {
            WaitingFor::Priority { .. } if state.stack.is_empty() => return None,
            WaitingFor::Priority { .. } => return Some(GameAction::PassPriority),
            WaitingFor::GameOver { .. }
            | WaitingFor::DeclareAttackers { .. }
            | WaitingFor::DeclareBlockers { .. } => return None,
            WaitingFor::TargetSelection {
                target_slots,
                selection,
                ..
            }
            | WaitingFor::TriggerTargetSelection {
                target_slots,
                selection,
                ..
            } => {
                let slot = &target_slots[selection.current_slot];
                // The progress carries the narrowed set when a constraint applies.
                let legal = if selection.current_legal_targets.is_empty() {
                    &slot.legal_targets
                } else {
                    &selection.current_legal_targets
                };
                offered = legal
                    .iter()
                    .filter_map(|target| match target {
                        TargetRef::Object(id) => Some(*id),
                        TargetRef::Player(_) => None,
                    })
                    .collect();
                let target = self
                    .targets
                    .iter()
                    .position(|target| legal.contains(target))
                    .map(|index| self.targets.remove(index));
                assert!(
                    target.is_some() || slot.optional,
                    "a target must be chosen among {legal:?}, wanted {:?}",
                    self.targets
                );
                GameAction::ChooseTarget { target }
            }
            WaitingFor::ChooseXValue { .. } => GameAction::ChooseX { value: self.x },
            WaitingFor::ModeChoice { .. } => {
                assert!(!self.modes.is_empty(), "no mode wanted");
                GameAction::SelectModes {
                    indices: self.modes.clone(),
                }
            }
            // The modes of an ability, of which there may be none.
            WaitingFor::AbilityModeChoice { .. } => GameAction::SelectModes {
                indices: self.modes.clone(),
            },
            WaitingFor::OptionalEffectChoice { .. } => GameAction::DecideOptionalEffect {
                accept: self.accept,
            },
            WaitingFor::CastOffer { kind, .. } => {
                let choice = if self.accept {
                    CastChoice::Cast
                } else {
                    CastChoice::Decline
                };
                match kind {
                    CastOfferKind::Cascade { .. } => GameAction::CascadeChoice { choice },
                    _ => GameAction::GraveyardPaidCastChoice { choice },
                }
            }
            WaitingFor::AlternativeCastChoice { .. } => GameAction::ChooseAlternativeCast {
                choice: if self.alternative {
                    AlternativeCastDecision::Alternative
                } else {
                    AlternativeCastDecision::Normal
                },
            },
            WaitingFor::OptionalCostChoice { .. } => GameAction::DecideOptionalCost {
                index: usize::from(!self.accept),
            },
            WaitingFor::UnlessPayment { .. } => GameAction::PayUnlessCost { pay: self.accept },
            // Which of several permanents goes first: as offered.
            WaitingFor::MemberOrderChoice { choices, .. } => {
                offered = choices.to_vec();
                GameAction::SelectCards {
                    cards: vec![choices[0]],
                }
            }
            // The payment window: pay automatically.
            WaitingFor::ManaPayment { .. } => GameAction::PassPriority,
            WaitingFor::SearchChoice { cards, count, .. } => {
                offered = cards.to_vec();
                self.cards(&offered, *count)
            }
            WaitingFor::DigChoice {
                selectable_cards,
                keep_count,
                ..
            } => {
                offered = selectable_cards.to_vec();
                self.cards(&offered, *keep_count)
            }
            WaitingFor::EffectZoneChoice { cards, count, .. }
            | WaitingFor::ChooseFromZoneChoice { cards, count, .. } => {
                offered = cards.to_vec();
                self.cards(&offered, *count)
            }
            WaitingFor::DiscardChoice { cards, count, .. } => {
                offered = cards.to_vec();
                self.cards(&offered, *count)
            }
            WaitingFor::PayCost { choices, count, .. } => {
                offered = choices.to_vec();
                self.cards(&offered, *count)
            }
            WaitingFor::CollectEvidenceChoice { cards, .. } => {
                offered = cards.to_vec();
                self.cards(&offered, offered.len())
            }
            // A copy keeps its targets.
            WaitingFor::CopyRetarget { .. } => GameAction::KeepAllCopyTargets,
            // Cards going to the bottom "in any order": as offered.
            WaitingFor::DigBottomOrder { cards, .. } => {
                offered = cards.to_vec();
                GameAction::SelectCards {
                    cards: cards.to_vec(),
                }
            }
            WaitingFor::ModalFaceChoice { .. } => GameAction::ChooseModalFace {
                back_face: self.back_face,
            },
            WaitingFor::CopyTargetChoice { valid_targets, .. } => {
                offered = valid_targets.to_vec();
                let copied = self.picks.iter().find(|card| offered.contains(card));
                GameAction::ChooseTarget {
                    target: Some(TargetRef::Object(*copied.expect("a creature to copy"))),
                }
            }
            WaitingFor::ReplacementChoice { .. } => GameAction::ChooseReplacement {
                index: self.replacement,
            },
            WaitingFor::ChooseManaColor { choice, .. } => {
                let choice = match choice {
                    ManaChoicePrompt::SingleColor { options } => {
                        ManaChoice::SingleColor(self.colour(options))
                    }
                    ManaChoicePrompt::Combination { options } => {
                        ManaChoice::Combination(options[0].clone())
                    }
                    ManaChoicePrompt::AnyCombination { count, options } => {
                        ManaChoice::Combination((0..*count).map(|_| self.colour(options)).collect())
                    }
                };
                GameAction::ChooseManaColor { choice, count: 1 }
            }
            WaitingFor::OrderTriggers { triggers, .. } => GameAction::OrderTriggers {
                order: (0..triggers.len()).collect(),
            },
            WaitingFor::NamedChoice {
                choice_type: ChoiceType::Player { .. },
                options,
                ..
            } => {
                let choice = self.player.expect("a player to choose").0.to_string();
                assert!(options.contains(&choice), "{choice} is not in {options:?}");
                GameAction::ChooseOption { choice }
            }
            other => panic!("unexpected prompt: {other:?}"),
        };
        self.asked.push(Asked {
            prompt: runner.waiting_for_kind(),
            player: state.waiting_for.acting_player().expect("a player answers"),
            offered,
        });
        Some(action)
    }
}

/// Answers prompts and passes priority until the stack is empty.
pub fn settle(runner: &mut GameRunner, answers: &mut Answers) {
    answer_while(runner, answers, |_| true);
}

/// The same, but stops at the next prompt of this kind and leaves it open.
pub fn settle_until(runner: &mut GameRunner, prompt: &str, answers: &mut Answers) {
    answer_while(runner, answers, |runner| {
        runner.waiting_for_kind() != prompt
    });
    assert_eq!(runner.waiting_for_kind(), prompt);
}

fn answer_while(
    runner: &mut GameRunner,
    answers: &mut Answers,
    go_on: impl Fn(&GameRunner) -> bool,
) {
    for _ in 0..300 {
        if !go_on(runner) {
            return;
        }
        let Some(action) = answers.answer(runner) else {
            return;
        };
        runner
            .act(action.clone())
            .unwrap_or_else(|error| panic!("{action:?} was refused: {error:?}"));
    }
    panic!("the game never settles: {:?}", runner.state().waiting_for);
}

fn begin(runner: &mut GameRunner, action: GameAction) {
    runner
        .act(action.clone())
        .unwrap_or_else(|error| panic!("{action:?} was refused: {error:?}"));
}

fn play(runner: &mut GameRunner, action: GameAction, answers: &mut Answers) {
    begin(runner, action);
    settle(runner, answers);
}

fn cast_action(runner: &GameRunner, spell: ObjectId) -> GameAction {
    GameAction::CastSpell {
        object_id: spell,
        card_id: runner.state().objects[&spell].card_id,
        targets: vec![],
        payment_mode: CastPaymentMode::Auto,
    }
}

pub fn cast(runner: &mut GameRunner, spell: ObjectId, answers: &mut Answers) {
    let action = cast_action(runner, spell);
    play(runner, action, answers);
}

/// Casts a spell and stops at the first prompt of this kind.
pub fn cast_until(runner: &mut GameRunner, spell: ObjectId, prompt: &str, answers: &mut Answers) {
    let action = cast_action(runner, spell);
    begin(runner, action);
    settle_until(runner, prompt, answers);
}

pub fn play_land(runner: &mut GameRunner, land: ObjectId, answers: &mut Answers) {
    let action = GameAction::PlayLand {
        object_id: land,
        card_id: runner.state().objects[&land].card_id,
    };
    play(runner, action, answers);
}

fn activate_action(source: ObjectId, index: usize) -> GameAction {
    GameAction::ActivateAbility {
        source_id: source,
        ability_index: index,
        payment_mode: CastPaymentMode::Auto,
    }
}

pub fn activate(runner: &mut GameRunner, source: ObjectId, index: usize, answers: &mut Answers) {
    play(runner, activate_action(source, index), answers);
}

/// Activates an ability and stops at the first prompt of this kind.
pub fn activate_until(
    runner: &mut GameRunner,
    source: ObjectId,
    index: usize,
    prompt: &str,
    answers: &mut Answers,
) {
    begin(runner, activate_action(source, index));
    settle_until(runner, prompt, answers);
}

/// Uses the first mana action offered on a permanent: the one for `colour` when it is given.
pub fn tap_for_mana(runner: &mut GameRunner, source: ObjectId, colour: Option<ManaType>) {
    let offered = legal_actions_full(runner.state())
        .2
        .get(&source)
        .cloned()
        .unwrap_or_default();
    let action = offered
        .iter()
        .find(|action| match action {
            GameAction::TapLandForMana { selection, .. }
            | GameAction::ActivateManaSource { selection } => {
                colour.is_none_or(|wanted| selection.mana_type == wanted)
            }
            GameAction::ActivateAbility { .. } => true,
            _ => false,
        })
        .unwrap_or_else(|| panic!("no mana action for {colour:?} among {offered:?}"))
        .clone();
    let mut answers = Answers {
        mana: colour.into_iter().collect(),
        ..Default::default()
    };
    play(runner, action, &mut answers);
}

/// Passes priority with an empty stack until `phase`, answering what comes up on the way. It
/// stops at the first priority of that phase, before any trigger there resolves.
pub fn pass_until(runner: &mut GameRunner, phase: Phase, answers: &mut Answers) {
    for _ in 0..200 {
        if runner.state().phase == phase {
            return;
        }
        let action = answers
            .answer(runner)
            .unwrap_or_else(|| match runner.state().waiting_for {
                WaitingFor::DeclareAttackers { .. } => GameAction::DeclareAttackers {
                    attacks: vec![],
                    bands: vec![],
                },
                WaitingFor::DeclareBlockers { .. } => GameAction::DeclareBlockers {
                    assignments: vec![],
                },
                _ => GameAction::PassPriority,
            });
        runner
            .act(action.clone())
            .unwrap_or_else(|error| panic!("{action:?} was refused: {error:?}"));
    }
    panic!("{phase:?} never comes");
}

/// The game as it comes back from a save, which is also what an undo restores.
pub fn reloaded(runner: &GameRunner) -> GameRunner {
    let save = serde_json::to_string(&PersistedGameState::capture(runner.state().clone()))
        .expect("the game is saved");
    let state = serde_json::from_str::<PersistedGameState>(&save)
        .expect("the save is read")
        .prepare_for_restore(PersistedRestoreFinalization::DeferUntilRehydrated)
        .expect("the save is accepted")
        .finalize_after_rehydration(|_| Ok(()))
        .expect("the game goes on");
    GameRunner::from_state(state)
}

pub fn can_cast(runner: &GameRunner, spell: ObjectId) -> bool {
    legal_actions(runner.state()).iter().any(
        |action| matches!(action, GameAction::CastSpell { object_id, .. } if *object_id == spell),
    )
}

pub fn zone(runner: &GameRunner, id: ObjectId) -> Zone {
    runner.state().objects[&id].zone
}

pub fn tapped(runner: &GameRunner, id: ObjectId) -> bool {
    runner.state().objects[&id].tapped
}

pub fn power_toughness(runner: &GameRunner, id: ObjectId) -> (i32, i32) {
    let object = &runner.state().objects[&id];
    (
        object.power(Reader::Outside).expect("a creature"),
        object.toughness(Reader::Outside).expect("a creature"),
    )
}

/// The mana a player has, by type; types without mana are left out.
pub fn mana_pool(runner: &GameRunner, player: PlayerId) -> BTreeMap<ManaType, usize> {
    let pool = &runner.state().players[usize::from(player.0)].mana_pool;
    [
        ManaType::White,
        ManaType::Blue,
        ManaType::Black,
        ManaType::Red,
        ManaType::Green,
        ManaType::Colorless,
    ]
    .into_iter()
    .map(|kind| (kind, pool.count_color(kind)))
    .filter(|(_, count)| *count > 0)
    .collect()
}

pub fn library(runner: &GameRunner, player: PlayerId) -> Vec<ObjectId> {
    runner.state().library_of(player).iter().copied().collect()
}

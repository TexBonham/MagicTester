//! The do-nothing opponent of solo practice, [`AiDifficulty::Passive`].
//!
//! Someone practising a deck alone needs the other seats only for what their
//! own cards read: a land each turn (Burgeoning, Exotic Orchard), and the same
//! answer every time an effect offers a payment (Smothering Tithe). So the seat
//! plays its land and refuses the rest.
//!
//! [`AiDifficulty::Passive`]: crate::config::AiDifficulty::Passive

use engine::ai_support::{AiDecisionContract, FilterPipeline};
use engine::types::ability::AdditionalCost;
use engine::types::actions::{
    GameAction, MulliganChoice, ResolutionOptionalPaymentChoice, UnlessCostBranch,
};
use engine::types::game_state::{CastOfferKind, GameState, ReplacementChoiceKind, WaitingFor};

/// The passive answer to the decision `contract` was issued for in `state`, or
/// `None` where there is none and the caller has to choose another way.
///
/// `None` is not "do nothing": a seat that answers nothing stops the game, so a
/// choice that cannot be refused (a cleanup discard, a forced attack) is left to
/// the ordinary chooser.
///
/// The answer is always picked out of the contract's candidates. A prompt that
/// lacks the refusal, such as a payment that is already under way, therefore
/// yields `None` as well.
pub fn choose_passive(state: &GameState, contract: &AiDecisionContract) -> Option<GameAction> {
    let issued = |is_answer: fn(&GameAction) -> bool| {
        contract
            .candidates
            .iter()
            .map(|candidate| &candidate.action)
            .find(|action| is_answer(action))
            .cloned()
    };
    match &state.waiting_for {
        WaitingFor::MulliganDecision { .. } => issued(|action| {
            matches!(
                action,
                GameAction::MulliganDecision {
                    choice: MulliganChoice::Keep
                }
            )
        }),
        WaitingFor::Priority { .. } => playable_land(state, contract)
            .or_else(|| issued(|action| matches!(action, GameAction::PassPriority))),
        WaitingFor::DeclareAttackers { .. } => issued(
            |action| matches!(action, GameAction::DeclareAttackers { attacks, .. } if attacks.is_empty()),
        ),
        WaitingFor::DeclareBlockers { .. } => issued(
            |action| matches!(action, GameAction::DeclareBlockers { assignments } if assignments.is_empty()),
        ),
        WaitingFor::UnlessPayment { .. } => {
            issued(|action| matches!(action, GameAction::PayUnlessCost { pay: false }))
        }
        WaitingFor::UnlessPaymentChooseCost { .. } => issued(|action| {
            matches!(
                action,
                GameAction::ChooseUnlessCostBranch {
                    choice: UnlessCostBranch::Decline
                }
            )
        }),
        // A miracle or madness card is offered on a draw or a discard, so these
        // two reach a seat that never casts of its own accord.
        WaitingFor::OptionalEffectChoice { .. }
        | WaitingFor::OpponentMayChoice { .. }
        | WaitingFor::TributeChoice { .. }
        | WaitingFor::MiracleReveal { .. }
        | WaitingFor::CastOffer {
            kind: CastOfferKind::Madness { .. },
            ..
        } => issued(|action| matches!(action, GameAction::DecideOptionalEffect { accept: false })),
        WaitingFor::ResolutionOptionalPaymentChoice { .. } => issued(|action| {
            matches!(
                action,
                GameAction::ChooseResolutionOptionalPaymentBranch {
                    choice: ResolutionOptionalPaymentChoice::Decline
                }
            )
        }),
        // Taking nothing refuses a search that allows it. Otherwise the library
        // stays closed and a card that fits is taken from the graveyard. A search
        // that is already through the library is left to the ordinary chooser.
        WaitingFor::SearchChoice {
            unopened_library: Some(_),
            ..
        } => {
            issued(|action| matches!(action, GameAction::SelectCards { cards } if cards.is_empty()))
                .or_else(|| issued(|action| matches!(action, GameAction::SelectCards { .. })))
        }
        // Paying nothing is how "you may pay any amount" and a request to assist
        // are refused. A minimum above zero makes the payment forced.
        WaitingFor::PayAmountChoice { min: 0, .. } => {
            issued(|action| matches!(action, GameAction::SubmitPayAmount { amount: 0 }))
        }
        WaitingFor::AssistPayment { .. } => {
            issued(|action| matches!(action, GameAction::CommitAssistPayment { generic: 0 }))
        }
        // Index 1 refuses in both prompts below. The kinds left out number
        // alternatives, one of which has to be taken.
        WaitingFor::OptionalCostChoice {
            cost: AdditionalCost::Optional { .. } | AdditionalCost::Kicker { .. },
            ..
        } => issued(|action| matches!(action, GameAction::DecideOptionalCost { index: 1 })),
        WaitingFor::ReplacementChoice {
            kind: ReplacementChoiceKind::OptionalBranch,
            ..
        } => issued(|action| matches!(action, GameAction::ChooseReplacement { index: 1 })),
        // Everything else is forced or has no plain refusal. A combat tax looks
        // refusable, but refusing it asks for the same declaration again, and
        // this seat only declares a creature when it has to.
        _ => None,
    }
}

/// The first land the seat may play now. The engine lists lands only while a
/// land drop is left in the seat's own main phase.
///
/// The list does not reflect every restriction on where a land may be played
/// from (Memory Vessel's "can't play cards from their hand"), so each land is
/// checked against the rules first. The seat would choose a refused land again
/// on every retry, and the game would stop there.
fn playable_land(state: &GameState, contract: &AiDecisionContract) -> Option<GameAction> {
    let legality = FilterPipeline::default_pipeline();
    contract
        .candidates
        .iter()
        .filter(|candidate| matches!(candidate.action, GameAction::PlayLand { .. }))
        .find(|candidate| legality.accepts(state, candidate))
        .map(|candidate| candidate.action.clone())
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use engine::ai_support::AiDecisionContract;
    use engine::game::combat::AttackTarget;
    use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
    use engine::game::scenario_db::GameScenarioDbExt;
    use engine::types::ability::{
        AbilityCost, AdditionalCost, AdditionalCostRepeatability, GameRestriction,
        ProhibitedActivity, QuantityExpr, RestrictionExpiry, RestrictionPlayerScope,
    };
    use engine::types::actions::{GameAction, MulliganChoice, UnlessCostBranch};
    use engine::types::card_type::CoreType;
    use engine::types::game_state::{
        CastOfferKind, CastPaymentMode, GameState, MulliganDecisionEntry, MulliganDecisionPhase,
        ReplacementChoiceKind, ResolutionOptionalPaymentOption, WaitingFor,
    };
    use engine::types::identifiers::ObjectId;
    use engine::types::mana::{ManaColor, ManaCost, ManaType, ManaUnit};
    use engine::types::phase::Phase;
    use engine::types::player::PlayerId;
    use engine::types::zones::Zone;
    use engine::types::ResolutionOptionalPaymentChoice;
    use rand::rngs::SmallRng;
    use rand::SeedableRng;

    use crate::auto_play::run_ai_actions_headless;
    use crate::config::{create_config, AiConfig, AiDifficulty, Platform};
    use crate::search::choose_action;
    use crate::session::AiSession;
    use crate::test_support::shared_integration_card_db;

    /// Selected by label, as the browser app and the bot runner do.
    fn passive_config() -> AiConfig {
        create_config(AiDifficulty::from_label("Passive"), Platform::Native)
    }

    fn issued(state: &GameState, bot: PlayerId) -> Vec<GameAction> {
        AiDecisionContract::issue(state, bot)
            .candidates
            .into_iter()
            .map(|candidate| candidate.action)
            .collect()
    }

    /// The bot's answers over twenty seeds, through the public chooser. The
    /// levels above sample their choice, so one seed could agree by luck.
    fn answers(state: &GameState, bot: PlayerId) -> Vec<GameAction> {
        let config = passive_config();
        (0..20)
            .map(|seed| {
                choose_action(state, bot, &config, &mut SmallRng::seed_from_u64(seed))
                    .unwrap_or_else(|| panic!("seed {seed}: no answer to {:?}", state.waiting_for))
            })
            .collect()
    }

    /// The answer is settled by the position, whatever the seed.
    fn assert_always_answers(state: &GameState, bot: PlayerId, expected: &GameAction) {
        for (seed, answer) in answers(state, bot).iter().enumerate() {
            assert_eq!(answer, expected, "seed {seed} at {:?}", state.waiting_for);
        }
    }

    /// A forced choice may vary with the seed, but the engine takes every answer.
    fn assert_every_answer_is_accepted(state: &GameState, bot: PlayerId) -> Vec<GameAction> {
        let answers = answers(state, bot);
        for answer in &answers {
            GameRunner::from_state(state.clone())
                .act(answer.clone())
                .unwrap_or_else(|error| panic!("{answer:?} was refused: {error:?}"));
        }
        answers
    }

    /// Pass priority and declare no combat for every seat until `stop` holds.
    fn advance_until(runner: &mut GameRunner, stop: impl Fn(&GameState) -> bool) {
        for _ in 0..64 {
            if stop(runner.state()) {
                return;
            }
            let action = match &runner.state().waiting_for {
                WaitingFor::Priority { .. } => GameAction::PassPriority,
                WaitingFor::DeclareAttackers { .. } => GameAction::DeclareAttackers {
                    attacks: vec![],
                    bands: vec![],
                },
                WaitingFor::DeclareBlockers { .. } => GameAction::DeclareBlockers {
                    assignments: vec![],
                },
                other => panic!("unexpected prompt on the way: {other:?}"),
            };
            runner.act(action).expect("the idle action is legal");
        }
        panic!("never got there, still at {:?}", runner.state().waiting_for);
    }

    fn play_land(state: &GameState, land: ObjectId) -> GameAction {
        GameAction::PlayLand {
            object_id: land,
            card_id: state.objects[&land].card_id,
        }
    }

    #[test]
    fn plays_a_land_and_passes_once_it_is_played() {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let first = scenario.add_land_to_hand(P0, "Forest").as_basic().id();
        let second = scenario.add_land_to_hand(P0, "Forest").as_basic().id();
        let mut runner = scenario.build();

        let play = play_land(runner.state(), first);
        assert_always_answers(runner.state(), P0, &play);
        runner.act(play).expect("the land is played");

        assert!(runner.state().players[0].hand.contains(&second));
        assert_always_answers(runner.state(), P0, &GameAction::PassPriority);
    }

    #[test]
    fn passes_with_a_castable_spell_and_the_mana_for_it() {
        let db = shared_integration_card_db();
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        scenario.with_life(P1, 3);
        scenario.add_basic_land(P0, ManaColor::Green);
        scenario.add_basic_land(P0, ManaColor::Green);
        scenario.add_basic_land(P0, ManaColor::Red);
        let bears = scenario.add_real_card(P0, "Grizzly Bears", Zone::Hand, db);
        let bolt = scenario.add_real_card(P0, "Lightning Bolt", Zone::Hand, db);
        let runner = scenario.build();

        let issued = issued(runner.state(), P0);
        for spell in [bears, bolt] {
            assert!(
                issued.iter().any(|action| matches!(
                    action,
                    GameAction::CastSpell { object_id, .. } if *object_id == spell
                )),
                "reach guard: both spells are castable, got {issued:?}"
            );
        }
        assert_always_answers(runner.state(), P0, &GameAction::PassPriority);
    }

    /// Memory Vessel ("they can't play cards from their hand") stops a land the
    /// contract still lists. Choosing it would be refused on every try, which
    /// stops the game.
    #[test]
    fn passes_when_a_restriction_forbids_the_only_land() {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let land = scenario.add_land_to_hand(P0, "Forest").as_basic().id();
        let vessel = scenario.add_card_to_library_top(P1, "Memory Vessel");
        let mut runner = scenario.build();
        runner
            .state_mut()
            .restrictions
            .push(GameRestriction::ProhibitActivity {
                source: vessel,
                affected_players: RestrictionPlayerScope::AllPlayers,
                expiry: RestrictionExpiry::EndOfTurn,
                activity: ProhibitedActivity::ProhibitPlayFromZone { zone: Zone::Hand },
            });

        let play = play_land(runner.state(), land);
        assert!(
            issued(runner.state(), P0).contains(&play),
            "reach guard: the contract lists the land"
        );
        GameRunner::from_state(runner.state().clone())
            .act(play)
            .expect_err("reach guard: the engine refuses the land");
        assert_always_answers(runner.state(), P0, &GameAction::PassPriority);
    }

    /// Auditore Ambush: "Target player searches their library and/or graveyard for a card named Ezio,
    /// Blade of Vengeance". The seat never looks into its library. It finds nothing, or the card that
    /// lies in its graveyard, which is public and has to be found.
    #[test]
    fn leaves_the_library_closed_in_an_and_or_search() {
        let db = shared_integration_card_db();
        for in_graveyard in [false, true] {
            let mut scenario = GameScenario::new();
            scenario.at_phase(Phase::PreCombatMain);
            let ambush = scenario.add_real_card(P0, "Auditore Ambush", Zone::Hand, db);
            scenario.with_mana_pool(
                P0,
                [
                    ManaType::Blue,
                    ManaType::Black,
                    ManaType::Black,
                    ManaType::Black,
                ]
                .map(|kind| ManaUnit::new(kind, ObjectId(0), false, vec![]))
                .to_vec(),
            );
            scenario.add_real_card(P1, "Ezio, Blade of Vengeance", Zone::Library, db);
            let buried = in_graveyard.then(|| {
                scenario.add_real_card(P1, "Ezio, Blade of Vengeance", Zone::Graveyard, db)
            });
            let mut runner = scenario.build();
            runner.cast(ambush).modes(&[1]).target_player(P1).resolve();

            assert!(
                issued(runner.state(), P1)
                    .contains(&GameAction::DecideOptionalEffect { accept: true }),
                "reach guard: the library is on offer"
            );
            assert_always_answers(
                runner.state(),
                P1,
                &GameAction::SelectCards {
                    cards: buried.into_iter().collect(),
                },
            );
        }
    }

    #[test]
    fn keeps_a_hand_without_lands() {
        let db = shared_integration_card_db();
        let mut scenario = GameScenario::new();
        for _ in 0..7 {
            scenario.add_real_card(P0, "Grizzly Bears", Zone::Hand, db);
        }
        let mut runner = scenario.build();
        runner.state_mut().waiting_for = WaitingFor::MulliganDecision {
            pending: vec![MulliganDecisionEntry {
                player: P0,
                mulligan_count: 0,
                free_reveals_taken: 0,
                phase: MulliganDecisionPhase::Declare,
            }],
            free_first_mulligan: false,
            declared: vec![],
        };

        assert_always_answers(
            runner.state(),
            P0,
            &GameAction::MulliganDecision {
                choice: MulliganChoice::Keep,
            },
        );
    }

    #[test]
    fn declares_no_attackers() {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        scenario.with_life(P1, 3);
        scenario.add_creature(P0, "Colossus", 5, 5);
        let mut runner = scenario.build();
        runner.advance_to_combat();

        assert!(
            issued(runner.state(), P0).iter().any(|action| matches!(
                action,
                GameAction::DeclareAttackers { attacks, .. } if !attacks.is_empty()
            )),
            "reach guard: a lethal attack is on offer"
        );
        assert_always_answers(
            runner.state(),
            P0,
            &GameAction::DeclareAttackers {
                attacks: vec![],
                bands: vec![],
            },
        );
    }

    /// Juggernaut "attacks each combat if able", so no attack is not an answer.
    #[test]
    fn declares_an_attack_it_is_forced_to_make() {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let juggernaut = scenario.add_real_card(
            P0,
            "Juggernaut",
            Zone::Battlefield,
            shared_integration_card_db(),
        );
        let mut runner = scenario.build();
        runner.advance_to_combat();

        for answer in assert_every_answer_is_accepted(runner.state(), P0) {
            assert!(
                matches!(
                    &answer,
                    GameAction::DeclareAttackers { attacks, .. }
                        if attacks.iter().any(|(attacker, _)| *attacker == juggernaut)
                ),
                "Juggernaut has to attack, got {answer:?}"
            );
        }
    }

    #[test]
    fn declares_no_blockers() {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let attacker = scenario.add_creature(P0, "Bear", 2, 2).id();
        scenario.add_creature(P1, "Colossus", 5, 5);
        let mut runner = scenario.build();
        runner.advance_to_combat();
        runner
            .declare_attackers(&[(attacker, AttackTarget::Player(P1))])
            .expect("the Bear attacks");
        advance_until(&mut runner, |state| {
            matches!(state.waiting_for, WaitingFor::DeclareBlockers { .. })
        });

        assert!(
            issued(runner.state(), P1).iter().any(|action| matches!(
                action,
                GameAction::DeclareBlockers { assignments } if !assignments.is_empty()
            )),
            "reach guard: a free block is on offer"
        );
        assert_always_answers(
            runner.state(),
            P1,
            &GameAction::DeclareBlockers {
                assignments: vec![],
            },
        );
    }

    /// Mana Leak on the bot's Grizzly Bears, with the {3} available. A payment
    /// of zero is declined too: the passive level answers before the shortcut
    /// that has every other level take a free one.
    #[test]
    fn never_pays_an_unless_cost() {
        let db = shared_integration_card_db();
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        for _ in 0..5 {
            scenario.add_basic_land(P0, ManaColor::Green);
        }
        let bears = scenario.add_real_card(P0, "Grizzly Bears", Zone::Hand, db);
        for _ in 0..2 {
            scenario.add_basic_land(P1, ManaColor::Blue);
        }
        let leak = scenario.add_real_card(P1, "Mana Leak", Zone::Hand, db);
        let mut runner = scenario.build();
        runner.cast(bears).commit();
        runner
            .act(GameAction::PassPriority)
            .expect("the bot passes with its spell on the stack");
        runner.cast(leak).target_object(bears).resolve();

        assert!(
            matches!(
                runner.state().waiting_for,
                WaitingFor::UnlessPayment { player: P0, .. }
            ),
            "reach guard: Mana Leak asks the bot, got {:?}",
            runner.state().waiting_for
        );
        let decline = GameAction::PayUnlessCost { pay: false };
        assert_always_answers(runner.state(), P0, &decline);

        let mut free = runner.state().clone();
        if let WaitingFor::UnlessPayment { cost, .. } = &mut free.waiting_for {
            *cost = AbilityCost::Mana {
                cost: ManaCost::zero(),
            };
        }
        assert_always_answers(&free, P0, &decline);

        runner.act(decline).expect("the bot declines");
        assert_eq!(runner.state().objects[&bears].zone, Zone::Graveyard);
    }

    /// Tergrid's Lantern: "loses 3 life unless they sacrifice a nonland
    /// permanent of their choice or discard a card."
    #[test]
    fn declines_every_branch_of_a_disjunctive_unless_cost() {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let lantern = scenario.add_real_card(
            P0,
            "Tergrid's Lantern",
            Zone::Battlefield,
            shared_integration_card_db(),
        );
        scenario.add_creature(P1, "Bear", 2, 2);
        scenario.add_card_to_hand(P1, "Card");
        let mut runner = scenario.build();
        runner.activate(lantern, 0).target_player(P1).resolve();

        assert!(
            matches!(
                runner.state().waiting_for,
                WaitingFor::UnlessPaymentChooseCost { player: P1, .. }
            ),
            "reach guard: the Lantern asks the bot, got {:?}",
            runner.state().waiting_for
        );
        assert_always_answers(
            runner.state(),
            P1,
            &GameAction::ChooseUnlessCostBranch {
                choice: UnlessCostBranch::Decline,
            },
        );
    }

    #[test]
    fn never_pays_for_smothering_tithe() {
        let treasures = |state: &GameState| {
            state
                .objects
                .values()
                .filter(|object| {
                    object.zone == Zone::Battlefield
                        && object.controller == P1
                        && object.card_types.subtypes.iter().any(|s| s == "Treasure")
                })
                .count()
        };
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::Upkeep);
        scenario.add_real_card(
            P1,
            "Smothering Tithe",
            Zone::Battlefield,
            shared_integration_card_db(),
        );
        scenario.add_basic_land(P0, ManaColor::White);
        scenario.add_basic_land(P0, ManaColor::White);
        scenario.with_library_top(P0, &["Drawn", "Next"]);
        let mut runner = scenario.build();
        advance_until(&mut runner, |state| {
            matches!(
                state.waiting_for,
                WaitingFor::OptionalEffectChoice { player: P0, .. }
            )
        });

        let decline = GameAction::DecideOptionalEffect { accept: false };
        assert_always_answers(runner.state(), P0, &decline);
        assert_eq!(treasures(runner.state()), 0);
        runner.act(decline).expect("the bot declines");
        assert_eq!(treasures(runner.state()), 1);
    }

    /// The bot (P1) at the payment prompt of the user's Minds Aglow: "Starting
    /// with you, each player may pay any amount of mana. Each player draws X
    /// cards, where X is the total amount of mana paid this way." The user has
    /// paid 1, and the bot has three untapped Islands.
    fn minds_aglow_asks_the_bot() -> GameRunner {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        for _ in 0..2 {
            scenario.add_basic_land(P0, ManaColor::Blue);
        }
        for _ in 0..3 {
            scenario.add_basic_land(P1, ManaColor::Blue);
        }
        for player in [P0, P1] {
            scenario.with_library_top(player, &["Card"; 8]);
        }
        let minds =
            scenario.add_real_card(P0, "Minds Aglow", Zone::Hand, shared_integration_card_db());
        let mut runner = scenario.build();
        cast(&mut runner, minds);
        for player in [P0, P1] {
            advance_until(&mut runner, |state| {
                matches!(state.waiting_for, WaitingFor::PayAmountChoice { .. })
            });
            assert!(
                matches!(
                    runner.state().waiting_for,
                    WaitingFor::PayAmountChoice { player: asked, min: 0, .. } if asked == player
                ),
                "reach guard: {player:?} is asked for any amount, got {:?}",
                runner.state().waiting_for
            );
            if player == P0 {
                runner
                    .act(GameAction::SubmitPayAmount { amount: 1 })
                    .expect("the user pays 1");
            }
        }
        runner
    }

    fn cast(runner: &mut GameRunner, spell: ObjectId) {
        let card_id = runner.state().objects[&spell].card_id;
        runner
            .act(GameAction::CastSpell {
                object_id: spell,
                card_id,
                targets: vec![],
                payment_mode: CastPaymentMode::Auto,
            })
            .expect("the spell is announced");
    }

    fn untapped_lands(state: &GameState, player: PlayerId) -> usize {
        state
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

    #[test]
    fn pays_nothing_when_it_may_pay_any_amount() {
        let mut runner = minds_aglow_asks_the_bot();
        assert!(
            issued(runner.state(), P1).contains(&GameAction::SubmitPayAmount { amount: 3 }),
            "reach guard: the bot could pay 3"
        );

        let nothing = GameAction::SubmitPayAmount { amount: 0 };
        assert_always_answers(runner.state(), P1, &nothing);
        runner.act(nothing).expect("the bot pays nothing");
        assert_eq!(untapped_lands(runner.state(), P1), 3);
        for player in &runner.state().players {
            assert_eq!(
                player.hand.len(),
                1,
                "{:?} draws for the user's 1 alone",
                player.id
            );
        }
    }

    /// With a minimum above zero the payment is forced, and still answered.
    #[test]
    fn pays_an_amount_it_is_forced_to_pay() {
        let mut state = minds_aglow_asks_the_bot().state().clone();
        if let WaitingFor::PayAmountChoice { min, .. } = &mut state.waiting_for {
            *min = 2;
        }
        assert_eq!(
            issued(&state, P1),
            [2, 3].map(|amount| GameAction::SubmitPayAmount { amount }),
            "reach guard: zero is not on offer"
        );
        assert_every_answer_is_accepted(&state, P1);
    }

    /// Play of the Game: "Assist (Another player can pay up to {6} of this
    /// spell's cost.)" The user names the bot as the helper.
    #[test]
    fn pays_nothing_towards_a_spell_it_is_asked_to_assist() {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        for _ in 0..8 {
            scenario.add_basic_land(P0, ManaColor::White);
        }
        for _ in 0..6 {
            scenario.add_basic_land(P1, ManaColor::White);
        }
        let spell = scenario.add_real_card(
            P0,
            "Play of the Game",
            Zone::Hand,
            shared_integration_card_db(),
        );
        let mut runner = scenario.build();
        cast(&mut runner, spell);
        runner
            .act(GameAction::ChooseAssistPlayer { player: Some(P1) })
            .expect("the user asks the bot to help");
        assert!(
            matches!(
                runner.state().waiting_for,
                WaitingFor::AssistPayment { chosen: P1, .. }
            ),
            "reach guard: the bot is asked, got {:?}",
            runner.state().waiting_for
        );
        GameRunner::from_state(runner.state().clone())
            .act(GameAction::CommitAssistPayment { generic: 6 })
            .expect("reach guard: the bot can afford the whole {6}");

        let nothing = GameAction::CommitAssistPayment { generic: 0 };
        assert_always_answers(runner.state(), P1, &nothing);
        runner.act(nothing).expect("the bot pays nothing");
        assert_eq!(untapped_lands(runner.state(), P1), 6);
    }

    /// Prompts of the same yes/no kind that a small board does not reach.
    #[test]
    fn declines_the_other_optional_effect_prompts() {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let source_id = scenario.add_creature(P1, "Source", 2, 2).id();
        let runner = scenario.build();

        let decline = GameAction::DecideOptionalEffect { accept: false };
        let prompts = [
            (
                WaitingFor::OpponentMayChoice {
                    player: P0,
                    decision_subject_id: None,
                    source_id,
                    source_display_name: Default::default(),
                    description: None,
                    remaining: vec![],
                },
                decline.clone(),
            ),
            (
                WaitingFor::TributeChoice {
                    player: P0,
                    source_id,
                    count: 2,
                },
                decline,
            ),
            (
                WaitingFor::ResolutionOptionalPaymentChoice {
                    player: P0,
                    source_id,
                    costs: vec![ResolutionOptionalPaymentOption {
                        index: 0,
                        cost: life_cost(2),
                    }],
                },
                GameAction::ChooseResolutionOptionalPaymentBranch {
                    choice: ResolutionOptionalPaymentChoice::Decline,
                },
            ),
        ];
        for (prompt, expected) in prompts {
            let mut state = runner.state().clone();
            state.waiting_for = prompt;
            assert_eq!(issued(&state, P0).len(), 2, "reach guard: a real choice");
            assert_always_answers(&state, P0, &expected);
        }
    }

    fn life_cost(value: i32) -> AbilityCost {
        AbilityCost::PayLife {
            amount: QuantityExpr::Fixed { value },
        }
    }

    #[test]
    fn declines_an_optional_additional_cost() {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let spell = scenario
            .add_creature_to_hand(P0, "Optional cost specimen", 2, 2)
            .with_mana_cost(ManaCost::zero())
            .with_additional_cost(AdditionalCost::Optional {
                cost: life_cost(2),
                printed_additional_cost_ordinal: None,
                repeatability: AdditionalCostRepeatability::Once,
            })
            .id();
        let mut runner = scenario.build();
        cast(&mut runner, spell);
        assert!(matches!(
            runner.state().waiting_for,
            WaitingFor::OptionalCostChoice { .. }
        ));

        let decline = GameAction::DecideOptionalCost { index: 1 };
        assert_always_answers(runner.state(), P0, &decline);
        runner.act(decline).expect("the bot declines");
        assert_eq!(runner.life(P0), 20);
    }

    /// Steam Vents: "you may pay 2 life. If you don't, it enters tapped."
    #[test]
    fn plays_a_shock_land_tapped() {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let vents =
            scenario.add_real_card(P0, "Steam Vents", Zone::Hand, shared_integration_card_db());
        let mut runner = scenario.build();
        let play = play_land(runner.state(), vents);
        assert_always_answers(runner.state(), P0, &play);
        runner.act(play).expect("the land is played");
        assert!(
            matches!(
                runner.state().waiting_for,
                WaitingFor::ReplacementChoice {
                    kind: ReplacementChoiceKind::OptionalBranch,
                    ..
                }
            ),
            "reach guard: the land asks for 2 life, got {:?}",
            runner.state().waiting_for
        );

        let decline = GameAction::ChooseReplacement { index: 1 };
        assert_always_answers(runner.state(), P0, &decline);
        runner.act(decline).expect("the bot declines");
        assert_eq!(runner.life(P0), 20);
        let vents = &runner.state().objects[&vents];
        assert_eq!((vents.zone, vents.tapped), (Zone::Battlefield, true));
    }

    /// Clearwater Pathway is a land on both faces, so the engine asks which.
    #[test]
    fn answers_which_face_of_a_two_sided_land_to_play() {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let pathway = scenario.add_real_card(
            P0,
            "Clearwater Pathway",
            Zone::Hand,
            shared_integration_card_db(),
        );
        let mut runner = scenario.build();
        let play = play_land(runner.state(), pathway);
        assert_always_answers(runner.state(), P0, &play);
        runner.act(play).expect("the land is announced");
        assert!(
            matches!(
                runner.state().waiting_for,
                WaitingFor::ModalFaceChoice { .. }
            ),
            "reach guard: the engine asks for a face, got {:?}",
            runner.state().waiting_for
        );

        let face = assert_every_answer_is_accepted(runner.state(), P0).remove(0);
        runner.act(face).expect("the face is chosen");
        assert_eq!(
            runner.state().objects[&pathway].zone,
            Zone::Battlefield,
            "the land drop is made"
        );
    }

    #[test]
    fn discards_down_to_hand_size_and_declines_the_madness_it_opens() {
        let db = shared_integration_card_db();
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        for _ in 0..9 {
            scenario.add_real_card(P0, "Basking Rootwalla", Zone::Hand, db);
        }
        let mut runner = scenario.build();
        advance_until(&mut runner, |state| {
            matches!(
                state.waiting_for,
                WaitingFor::DiscardToHandSize { player: P0, .. }
            )
        });

        let discard = assert_every_answer_is_accepted(runner.state(), P0).remove(0);
        assert!(
            matches!(&discard, GameAction::SelectCards { cards } if cards.len() == 2),
            "two of nine cards go, got {discard:?}"
        );
        runner.act(discard).expect("the bot discards");
        assert_eq!(runner.state().players[0].hand.len(), 7);

        advance_until(&mut runner, |state| {
            matches!(
                state.waiting_for,
                WaitingFor::CastOffer {
                    kind: CastOfferKind::Madness { .. },
                    ..
                }
            )
        });
        assert!(
            issued(runner.state(), P0)
                .iter()
                .any(|action| matches!(action, GameAction::CastSpellAsMadness { .. })),
            "reach guard: madness {{0}} is affordable"
        );
        assert_always_answers(
            runner.state(),
            P0,
            &GameAction::DecideOptionalEffect { accept: false },
        );
    }

    #[test]
    fn declines_to_reveal_a_drawn_miracle_card() {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::Upkeep);
        scenario.add_basic_land(P0, ManaColor::Blue);
        scenario.add_basic_land(P0, ManaColor::Blue);
        scenario.add_real_card(
            P0,
            "Temporal Mastery",
            Zone::Library,
            shared_integration_card_db(),
        );
        let mut runner = scenario.build();
        advance_until(&mut runner, |state| {
            matches!(
                state.waiting_for,
                WaitingFor::MiracleReveal { player: P0, .. }
            )
        });

        assert_always_answers(
            runner.state(),
            P0,
            &GameAction::DecideOptionalEffect { accept: false },
        );
    }

    /// Three passive seats play four turns each through the headless driver the
    /// bot runner uses: one land every turn, and nothing else but the answers
    /// the turn structure asks for.
    #[test]
    fn a_table_of_passive_seats_plays_one_land_a_turn_and_never_stalls() {
        const LAST_TURN: u32 = 13;
        let db = shared_integration_card_db();
        let seats = [P0, P1, PlayerId(2)];
        let mut scenario = GameScenario::new_n_player(3, 42);
        scenario.at_phase(Phase::PreCombatMain);
        for seat in seats {
            for _ in 0..8 {
                scenario.add_real_card(seat, "Forest", Zone::Hand, db);
            }
            for _ in 0..10 {
                scenario.add_real_card(seat, "Forest", Zone::Library, db);
                scenario.add_real_card(seat, "Grizzly Bears", Zone::Library, db);
            }
        }
        let mut state = scenario.build().state().clone();
        let players = HashSet::from(seats);
        let configs: HashMap<_, _> = seats.map(|seat| (seat, passive_config())).into();
        let session = AiSession::arc_from_game(&state);
        let mut rng = SmallRng::seed_from_u64(7);

        let mut land_turns = Vec::new();
        while state.turn_number <= LAST_TURN {
            let run = run_ai_actions_headless(&mut state, &players, &configs, &mut rng, &session);
            assert!(!run.results.is_empty(), "the table stalled: {:?}", run.stop);
            for result in &run.results {
                match &result.action {
                    GameAction::PlayLand { .. } => land_turns.push(result.state.turn_number),
                    GameAction::PassPriority | GameAction::SelectCards { .. } => {}
                    other => panic!("a passive seat took {other:?}"),
                }
            }
        }
        land_turns.retain(|turn| *turn <= LAST_TURN);
        assert_eq!(land_turns, (2..=LAST_TURN).collect::<Vec<_>>());
    }
}

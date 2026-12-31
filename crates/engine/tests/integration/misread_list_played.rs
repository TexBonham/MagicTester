//! Printed cards that `confirmed-misparses.toml` listed as misread and that play as they
//! read. Each test plays the clause that the list named, with the card's MTGJSON text and
//! through public `GameRunner` actions; the rows go with this file. Cards whose clause
//! another test already plays have no test here.
//!
//! Cards in the committed fixture are loaded as printed (`add_real_card`), the others are
//! parsed from their verbatim text. Helper spells are short invented texts.

use engine::game::combat::AttackTarget;
use engine::game::game_object::AttachTarget;
use engine::game::merge::MergeSide;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::game::scenario_db::GameScenarioDbExt;
use engine::game::triggers::drain_order_triggers_with_identity;
use engine::types::ability::TargetRef;
use engine::types::actions::{AlternativeCastDecision, GameAction};
use engine::types::card_type::CoreType;
use engine::types::counter::CounterType;
use engine::types::events::GameEvent;
use engine::types::game_state::{CastingVariant, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::{ManaColor, ManaCost, ManaCostShard, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

use crate::support::shared_card_db;

const P2: PlayerId = PlayerId(2);

// Verbatim MTGJSON texts of cards that the fixture doesn't hold.
const WHIP_OF_EREBOS: &str = "Creatures you control have lifelink.\n{2}{B}{B}, {T}: Return target creature card from your graveyard to the battlefield. It gains haste. Exile it at the beginning of the next end step. If it would leave the battlefield, exile it instead of putting it anywhere else. Activate only as a sorcery.";
const ENDURING_COURAGE: &str = "Whenever another creature you control enters, it gets +2/+0 and gains haste until end of turn.\nWhen Enduring Courage dies, if it was a creature, return it to the battlefield under its owner's control. It's an enchantment. (It's not a creature.)";
const NOT_DEAD_AFTER_ALL: &str = "Until end of turn, target creature you control gains \"When this creature dies, return it to the battlefield tapped under its owner's control, then create a Wicked Role token attached to it.\" (Enchanted creature gets +1/+1. When this token is put into a graveyard, each opponent loses 1 life.)";
const SILVER_SHROUD_COSTUME: &str = "Flash\nWhen this Equipment enters, attach it to target creature you control. That creature gains shroud until end of turn. (It can't be the target of spells or abilities.)\nEquipped creature can't be blocked.\nEquip {3}";
const MASSACRE_GIRL: &str = "Menace\nWhen Massacre Girl enters, each other creature gets -1/-1 until end of turn. Whenever a creature dies this turn, each creature other than Massacre Girl gets -1/-1 until end of turn.";
const ARWEN: &str = "Each other creature you control enters with a number of additional +1/+1 counters on it equal to Arwen's toughness.";
const PORT_RAZER: &str = "Whenever this creature deals combat damage to a player, untap each creature you control. After this phase, there is an additional combat phase.\nThis creature can't attack a player it has already attacked this turn.";
const BLOODTHIRSTER: &str = "Flying, trample\nWhenever this creature deals combat damage to a player, untap it. After this phase, there is an additional combat phase.\nThis creature can't attack a player it has already attacked this turn.";
const STUMP_STOMP: &str = "Target creature you control deals damage equal to its power to target creature or planeswalker you don't control.";
const EXPERIMENTAL_AUGURY: &str = "Look at the top three cards of your library. Put one of them into your hand and the rest on the bottom of your library in any order. Proliferate. (Choose any number of permanents and/or players, then give each another counter of each kind already there.)";
const FULL_THROTTLE: &str = "After this main phase, there are two additional combat phases.\nAt the beginning of each combat this turn, untap all creatures that attacked this turn.";
const LAST_CHANCE: &str = "Take an extra turn after this one. At the beginning of that turn's end step, you lose the game.";

const MURDER: &str = "Destroy target creature.";
const UNSUMMON: &str = "Return target creature to its owner's hand.";

fn main_phase(players: u8) -> GameScenario {
    let mut scenario = GameScenario::new_n_player(players, 42);
    scenario.at_phase(Phase::PreCombatMain);
    for seat in 0..players {
        scenario.with_library_top(
            PlayerId(seat),
            &["Filler One", "Filler Two", "Filler Three", "Filler Four"],
        );
    }
    scenario
}

/// Five mana of each color and five colorless for `player`, in the phase the scenario
/// starts in.
fn fund(scenario: &mut GameScenario, player: PlayerId) {
    scenario.with_mana_pool(player, mana());
}

fn mana() -> Vec<ManaUnit> {
    [
        ManaType::White,
        ManaType::Blue,
        ManaType::Black,
        ManaType::Red,
        ManaType::Green,
        ManaType::Colorless,
    ]
    .into_iter()
    .flat_map(|kind| (0..5).map(move |_| ManaUnit::new(kind, ObjectId(0), false, vec![])))
    .collect()
}

fn printed(scenario: &mut GameScenario, player: PlayerId, name: &str, zone: Zone) -> ObjectId {
    scenario.add_real_card(
        player,
        name,
        zone,
        shared_card_db().expect("printed fixture"),
    )
}

/// An instant without a cost in `player`'s hand.
fn instant(scenario: &mut GameScenario, player: PlayerId, name: &str, text: &str) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(player, name, true, text)
        .with_mana_cost(ManaCost::generic(0))
        .id()
}

fn zone(runner: &GameRunner, id: ObjectId) -> Zone {
    runner.state().objects[&id].zone
}

fn power_toughness(runner: &GameRunner, id: ObjectId) -> (i32, i32) {
    let object = &runner.state().objects[&id];
    (
        object.power(Reader::Outside).unwrap_or(0),
        object.toughness(Reader::Outside).unwrap_or(0),
    )
}

fn plus_counters(runner: &GameRunner, id: ObjectId) -> u32 {
    runner.state().objects[&id]
        .counters(Reader::Outside)
        .get(&CounterType::Plus1Plus1)
        .copied()
        .unwrap_or(0)
}

/// Passes priority until the stack is empty and the turn waits for its player again.
/// `answer` answers every other prompt.
fn settle(
    runner: &mut GameRunner,
    mut answer: impl FnMut(&WaitingFor) -> GameAction,
) -> Vec<GameEvent> {
    let mut events = Vec::new();
    for _ in 0..200 {
        let waiting = runner.state().waiting_for.clone();
        match &waiting {
            WaitingFor::OrderTriggers { .. } => {
                drain_order_triggers_with_identity(runner.state_mut());
            }
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => return events,
            WaitingFor::Priority { .. } => {
                events.extend(runner.pass_holding_team().expect("priority passes"))
            }
            prompt => {
                let action = answer(prompt);
                events.extend(
                    runner
                        .act(action.clone())
                        .unwrap_or_else(|error| panic!("{action:?} for {prompt:?}: {error:?}"))
                        .events,
                );
            }
        }
    }
    panic!("the stack did not settle");
}

/// Resolves only the spell on top of the stack; what it triggers stays on the stack.
fn resolve_spell(runner: &mut GameRunner) {
    let top = |runner: &GameRunner| runner.state().stack.last().map(|entry| entry.id);
    let spell = top(runner);
    for _ in 0..10 {
        if top(runner) != spell {
            return;
        }
        runner.pass_holding_team().expect("priority passes");
    }
    panic!("the spell did not resolve");
}

fn no_prompt(prompt: &WaitingFor) -> GameAction {
    panic!("unexpected prompt {prompt:?}")
}

/// Answers a trigger's target prompt with `target`.
fn target(target: ObjectId) -> impl FnMut(&WaitingFor) -> GameAction {
    move |prompt| match prompt {
        WaitingFor::TriggerTargetSelection { .. } => GameAction::ChooseTarget {
            target: Some(TargetRef::Object(target)),
        },
        other => panic!("unexpected prompt {other:?}"),
    }
}

/// Passes priority until the current player may declare attackers.
fn to_attackers(runner: &mut GameRunner) {
    for _ in 0..60 {
        match runner.state().waiting_for.clone() {
            WaitingFor::DeclareAttackers { .. } => return,
            WaitingFor::OrderTriggers { .. } => {
                drain_order_triggers_with_identity(runner.state_mut());
            }
            WaitingFor::DeclareBlockers { .. } => {
                runner.declare_blockers(&[]).expect("no blocks");
            }
            WaitingFor::Priority { .. } => {
                runner.pass_holding_team().expect("priority passes");
            }
            other => panic!("no attack declaration, but {other:?}"),
        }
    }
    panic!("no attack declaration came");
}

/// Passes priority, declines attacks and blocks and discards the first cards until `done`.
fn pass_until(runner: &mut GameRunner, done: impl Fn(&GameRunner) -> bool) {
    for _ in 0..200 {
        if done(runner) {
            return;
        }
        match runner.state().waiting_for.clone() {
            WaitingFor::DeclareAttackers { .. } => {
                runner.declare_attackers(&[]).expect("no attack");
            }
            WaitingFor::DeclareBlockers { .. } => {
                runner.declare_blockers(&[]).expect("no blocks");
            }
            WaitingFor::OrderTriggers { .. } => {
                drain_order_triggers_with_identity(runner.state_mut());
            }
            WaitingFor::DiscardToHandSize { count, cards, .. } => {
                runner
                    .act(GameAction::SelectCards {
                        cards: cards.into_iter().take(count).collect(),
                    })
                    .expect("discards");
            }
            WaitingFor::Priority { .. } => {
                runner.pass_holding_team().expect("priority passes");
            }
            other => panic!("unexpected prompt {other:?}"),
        }
    }
    panic!("the awaited moment did not come");
}

/// Activates ability `index` of `source` (its mana is in the pool) and leaves it on the
/// stack.
fn activate(runner: &mut GameRunner, source: ObjectId, index: usize) {
    runner
        .act(GameAction::ActivateAbility {
            source_id: source,
            ability_index: index,
            payment_mode: Default::default(),
        })
        .expect("the ability is activated");
}

// ---- creatures that leave and come back ----

/// Whip of Erebos: "It gains haste. Exile it at the beginning of the next end step. If it
/// would leave the battlefield, exile it instead of putting it anywhere else."
#[test]
fn whip_of_erebos_exiles_its_creature_wherever_it_would_go() {
    for leave in [Some(MURDER), Some(UNSUMMON), None] {
        let mut scenario = main_phase(2);
        fund(&mut scenario, P0);
        let whip = scenario
            .add_artifact_from_oracle(P0, "Whip of Erebos", WHIP_OF_EREBOS)
            .id();
        let bear = scenario
            .add_creature_to_graveyard(P0, "Grizzly Bears", 2, 2)
            .id();
        let removal = instant(&mut scenario, P1, "Removal", leave.unwrap_or(MURDER));
        let mut runner = scenario.build();
        runner.activate(whip, 0).target_object(bear).resolve();
        assert_eq!(zone(&runner, bear), Zone::Battlefield, "reach");
        assert!(runner.state().objects[&bear].has_keyword(&Keyword::Haste));
        if leave.is_some() {
            runner.pass_holding_team().expect("P0 passes to P1");
            runner.cast(removal).target_object(bear).resolve();
        } else {
            pass_until(&mut runner, |r| r.state().phase == Phase::End);
            settle(&mut runner, no_prompt);
        }
        assert_eq!(zone(&runner, bear), Zone::Exile, "{leave:?}");
    }
}

/// Enduring Courage: "When Enduring Courage dies, if it was a creature, return it to the
/// battlefield under its owner's control. It's an enchantment." P1 controls P0's card.
#[test]
fn enduring_courage_returns_to_its_owner_as_a_mere_enchantment() {
    let mut scenario = main_phase(2);
    let courage = scenario
        .add_creature_from_oracle(P0, "Enduring Courage", 3, 3, ENDURING_COURAGE)
        .controlled_by(P1)
        .id();
    let murder = instant(&mut scenario, P0, "Murder", MURDER);
    let vindicate = instant(&mut scenario, P0, "Vindicate", "Destroy target permanent.");
    let mut runner = scenario.build();
    runner.cast(murder).target_object(courage).resolve();
    settle(&mut runner, no_prompt);
    let returned = &runner.state().objects[&courage];
    assert_eq!(returned.zone, Zone::Battlefield);
    assert_eq!(returned.controller, P0, "its owner's control");
    assert!(returned
        .card_types
        .core_types
        .contains(&CoreType::Enchantment));
    assert!(!returned.card_types.core_types.contains(&CoreType::Creature));

    // It wasn't a creature the second time, so it stays dead.
    runner.cast(vindicate).target_object(courage).resolve();
    settle(&mut runner, no_prompt);
    assert_eq!(zone(&runner, courage), Zone::Graveyard);
}

/// Not Dead After All on a creature that P1 owns and P0 controls: it returns tapped under
/// P1's control, with a Wicked Role that P0 controls. Without the creature, no Role.
#[test]
fn not_dead_after_all_returns_the_creature_tapped_under_its_owner_with_the_role() {
    for exiled_in_response in [false, true] {
        let mut scenario = main_phase(2);
        let bear = scenario
            .add_creature(P1, "Grizzly Bears", 2, 2)
            .controlled_by(P0)
            .id();
        let charm = instant(&mut scenario, P0, "Not Dead After All", NOT_DEAD_AFTER_ALL);
        let murder = instant(&mut scenario, P0, "Murder", MURDER);
        let purge = instant(
            &mut scenario,
            P0,
            "Purge",
            "Exile target card from a graveyard.",
        );
        let mut runner = scenario.build();
        runner.cast(charm).target_object(bear).resolve();
        runner.cast(murder).target_object(bear).commit();
        resolve_spell(&mut runner);
        assert_eq!(zone(&runner, bear), Zone::Graveyard, "reach: it died");
        assert_eq!(runner.state().stack.len(), 1, "reach: its trigger waits");
        if exiled_in_response {
            runner.cast(purge).target_object(bear).commit();
        }
        settle(&mut runner, no_prompt);
        let role = runner
            .state()
            .battlefield
            .iter()
            .copied()
            .find(|id| runner.state().objects[id].name == "Wicked Role");
        if exiled_in_response {
            assert_eq!(zone(&runner, bear), Zone::Exile);
            assert_eq!(role, None, "no creature, no Role");
            continue;
        }
        let returned = &runner.state().objects[&bear];
        assert_eq!(returned.zone, Zone::Battlefield);
        assert!(returned.tapped);
        assert_eq!(returned.controller, P1, "its owner's control");
        let role = &runner.state().objects[&role.expect("the Role was created")];
        assert_eq!(role.controller, P0, "P0 created the Role");
        assert_eq!(role.attached_to, Some(AttachTarget::Object(bear)));
        assert_eq!(power_toughness(&runner, bear), (3, 3));
    }
}

/// Hostage Taker: "exile another target creature or artifact until this creature leaves the
/// battlefield. You may cast that card for as long as it remains exiled, and mana of any
/// type can be spent to cast that spell."
#[test]
fn hostage_taker_casts_the_hostage_with_any_mana_or_gives_it_back() {
    for cast_it in [true, false] {
        let mut scenario = main_phase(2);
        let blue_black: Vec<ManaUnit> = [ManaType::Blue, ManaType::Blue, ManaType::Black]
            .into_iter()
            .chain([ManaType::Black; 4])
            .map(|kind| ManaUnit::new(kind, ObjectId(0), false, vec![]))
            .collect();
        scenario.with_mana_pool(P0, blue_black);
        let taker = printed(&mut scenario, P0, "Hostage Taker", Zone::Hand);
        let bear = scenario
            .add_creature(P1, "Grizzly Bears", 2, 2)
            .with_mana_cost(ManaCost::Cost {
                shards: vec![ManaCostShard::Green],
                generic: 1,
            })
            .id();
        let murder = instant(&mut scenario, P0, "Murder", MURDER);
        let mut runner = scenario.build();
        runner.cast(taker).commit();
        settle(&mut runner, target(bear));
        assert_eq!(zone(&runner, bear), Zone::Exile, "reach");
        if cast_it {
            runner.cast(bear).resolve();
            assert_eq!(zone(&runner, bear), Zone::Battlefield, "cast without {{G}}");
            assert_eq!(runner.state().objects[&bear].controller, P0);
        }
        runner.cast(murder).target_object(taker).resolve();
        settle(&mut runner, no_prompt);
        assert_eq!(zone(&runner, taker), Zone::Graveyard, "reach");
        assert_eq!(zone(&runner, bear), Zone::Battlefield);
        let expected = if cast_it { P0 } else { P1 };
        assert_eq!(runner.state().objects[&bear].controller, expected);
    }
}

/// Ifrit, Warden of Inferno: "II, III — Add {R}{R}{R}{R}. If Ifrit has three or more lore
/// counters on it, exile it, then return it to the battlefield (front face up)."
#[test]
fn ifrit_stays_for_chapter_two_and_returns_as_clive_after_chapter_three() {
    let mut scenario = main_phase(2);
    fund(&mut scenario, P0);
    let ifrit = printed(
        &mut scenario,
        P0,
        "Clive, Ifrit's Dominant",
        Zone::Battlefield,
    );
    let mut runner = scenario.build();
    activate(&mut runner, ifrit, 0);
    settle(&mut runner, no_prompt);
    assert_eq!(
        runner.state().objects[&ifrit].name,
        "Ifrit, Warden of Inferno",
        "reach"
    );
    let red = |runner: &GameRunner| {
        runner.state().players[0]
            .mana_pool
            .count_color(ManaType::Red)
    };
    for (lore, name) in [
        (2, "Ifrit, Warden of Inferno"),
        (3, "Clive, Ifrit's Dominant"),
    ] {
        let turn = runner.state().turn_number;
        pass_until(&mut runner, |r| {
            r.state().turn_number > turn
                && r.state().active_player == P0
                && r.state().phase == Phase::PreCombatMain
        });
        assert_eq!(red(&runner), 0, "reach: the mana comes with the chapter");
        settle(&mut runner, |prompt| match prompt {
            WaitingFor::OptionalEffectChoice { .. } => {
                GameAction::DecideOptionalEffect { accept: false }
            }
            other => panic!("unexpected prompt {other:?}"),
        });
        assert_eq!(red(&runner), 4, "chapter {lore} adds {{R}}{{R}}{{R}}{{R}}");
        assert_eq!(zone(&runner, ifrit), Zone::Battlefield);
        assert_eq!(runner.state().objects[&ifrit].name, name, "chapter {lore}");
    }
}

/// Silver Shroud Costume: "When this Equipment enters, attach it to target creature you
/// control. That creature gains shroud until end of turn."
#[test]
fn silver_shroud_costume_attaches_itself_and_shrouds_its_wearer() {
    let mut scenario = main_phase(2);
    let bear = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let costume = scenario
        .add_artifact_to_hand_from_oracle(P0, "Silver Shroud Costume", SILVER_SHROUD_COSTUME)
        .with_subtypes(vec!["Equipment"])
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();
    runner.cast(costume).commit();
    settle(&mut runner, target(bear));
    assert_eq!(
        runner.state().objects[&costume].attached_to,
        Some(AttachTarget::Object(bear))
    );
    assert!(runner.state().objects[&bear].has_keyword(&Keyword::Shroud));
    let turn = runner.state().turn_number;
    pass_until(&mut runner, |r| r.state().turn_number > turn);
    assert!(!runner.state().objects[&bear].has_keyword(&Keyword::Shroud));
    assert_eq!(
        runner.state().objects[&costume].attached_to,
        Some(AttachTarget::Object(bear)),
        "only the shroud ends"
    );
}

/// Toph, the First Metalbender: nontoken artifacts are lands, and at the beginning of her
/// controller's end step one of them is earthbent (two counters, back tapped when it dies).
#[test]
fn toph_earthbends_an_artifact_at_her_controllers_end_step() {
    let mut scenario = main_phase(2);
    printed(
        &mut scenario,
        P0,
        "Toph, the First Metalbender",
        Zone::Battlefield,
    );
    let relic = scenario
        .add_artifact_from_oracle(P0, "Relic", "{T}: Add {C}.")
        .id();
    let murder = instant(&mut scenario, P1, "Murder", MURDER);
    let mut runner = scenario.build();
    pass_until(&mut runner, |r| r.state().phase == Phase::End);
    settle(&mut runner, target(relic));
    let earthbent = &runner.state().objects[&relic].card_types.core_types;
    for kind in [CoreType::Artifact, CoreType::Land, CoreType::Creature] {
        assert!(earthbent.contains(&kind), "{kind:?} in {earthbent:?}");
    }
    assert_eq!(power_toughness(&runner, relic), (2, 2));
    let turn = runner.state().turn_number;
    pass_until(&mut runner, |r| {
        r.state().turn_number > turn && r.state().phase == Phase::PreCombatMain
    });
    runner.cast(murder).target_object(relic).resolve();
    settle(&mut runner, no_prompt);
    assert_eq!(zone(&runner, relic), Zone::Battlefield);
    assert!(runner.state().objects[&relic].tapped);
    assert_eq!(runner.state().objects[&relic].controller, P0);
    assert_eq!(plus_counters(&runner, relic), 0, "a new object");
}

// ---- combat ----

/// Port Razer and Bloodthirster: "This creature can't attack a player it has already
/// attacked this turn." In the additional combat only the other opponent is left.
#[test]
fn an_additional_combat_leaves_only_the_player_not_attacked_yet() {
    for (name, text) in [("Port Razer", PORT_RAZER), ("Bloodthirster", BLOODTHIRSTER)] {
        let mut scenario = main_phase(3);
        let raider = scenario.add_creature_from_oracle(P0, name, 4, 4, text).id();
        let mut runner = scenario.build();
        to_attackers(&mut runner);
        runner
            .declare_attackers(&[(raider, AttackTarget::Player(P1))])
            .expect("the first attack");
        to_attackers(&mut runner);
        assert_eq!(runner.life(P1), 16, "reach: {name} hit P1");
        assert!(!runner.state().objects[&raider].tapped, "{name} untapped");
        runner
            .declare_attackers(&[(raider, AttackTarget::Player(P1))])
            .expect_err("the same player again");
        runner
            .declare_attackers(&[(raider, AttackTarget::Player(P2))])
            .expect("the other opponent");
        to_attackers(&mut runner);
        assert_eq!(runner.life(P2), 16, "{name} hit P2");
    }
}

/// Full Throttle: "At the beginning of each combat this turn, untap all creatures that
/// attacked this turn." One attacker for all three combats; a creature that is tapped
/// without having attacked stays tapped.
#[test]
fn full_throttle_untaps_the_attackers_for_each_combat() {
    let mut scenario = main_phase(2);
    let bear = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let idle = scenario.add_creature(P0, "Small Elf", 1, 1).id();
    let throttle = scenario
        .add_spell_to_hand_from_oracle(P0, "Full Throttle", false, FULL_THROTTLE)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();
    runner.state_mut().objects.get_mut(&idle).unwrap().tapped = true;
    runner.cast(throttle).resolve();
    for combat in 1..=3 {
        to_attackers(&mut runner);
        assert!(
            !runner.state().objects[&bear].tapped,
            "untapped for combat {combat}"
        );
        assert!(runner.state().objects[&idle].tapped, "it never attacked");
        runner
            .declare_attackers(&[(bear, AttackTarget::Player(P1))])
            .expect("the bear attacks again");
        assert!(runner.state().objects[&bear].tapped, "reach");
        pass_until(&mut runner, |r| {
            r.life(P1) == 20 - 2 * combat
                && matches!(r.state().waiting_for, WaitingFor::Priority { .. })
        });
    }
}

/// Skyhunter Strike Force's melee: +1/+1 for each opponent attacked, until end of turn.
#[test]
fn melee_counts_the_attacked_opponents_and_wears_off() {
    let mut scenario = main_phase(3);
    let hunter = printed(
        &mut scenario,
        P0,
        "Skyhunter Strike Force",
        Zone::Battlefield,
    );
    let bear = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let mut runner = scenario.build();
    let (power, toughness) = power_toughness(&runner, hunter);
    to_attackers(&mut runner);
    runner
        .declare_attackers(&[
            (hunter, AttackTarget::Player(P1)),
            (bear, AttackTarget::Player(P2)),
        ])
        .expect("two opponents attacked");
    settle(&mut runner, no_prompt);
    assert_eq!(power_toughness(&runner, hunter), (power + 2, toughness + 2));
    let turn = runner.state().turn_number;
    pass_until(&mut runner, |r| r.state().turn_number > turn);
    assert_eq!(power_toughness(&runner, hunter), (power, toughness));
}

/// Massacre Girl: "Whenever a creature dies this turn, each creature other than Massacre
/// Girl gets -1/-1 until end of turn." The chain ends with the turn.
#[test]
fn massacre_girl_chains_deaths_until_the_turn_ends() {
    let mut scenario = main_phase(2);
    let small = scenario.add_creature(P1, "One", 1, 1).id();
    let middle = scenario.add_creature(P0, "Two", 2, 2).id();
    let big = scenario.add_creature(P1, "Five", 5, 5).id();
    let girl = scenario
        .add_creature_to_hand_from_oracle(P0, "Massacre Girl", 4, 4, MASSACRE_GIRL)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let lamb = scenario
        .add_creature_to_hand(P0, "Lamb", 0, 1)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let murder = instant(&mut scenario, P0, "Murder", MURDER);
    let mut runner = scenario.build();
    runner.cast(girl).commit();
    settle(&mut runner, no_prompt);
    // -1/-1, One dies: -1/-1, Two dies: -1/-1.
    assert_eq!(zone(&runner, small), Zone::Graveyard);
    assert_eq!(zone(&runner, middle), Zone::Graveyard);
    assert_eq!(power_toughness(&runner, big), (2, 2));
    assert_eq!(power_toughness(&runner, girl), (4, 4));

    let turn = runner.state().turn_number;
    pass_until(&mut runner, |r| {
        r.state().turn_number == turn + 2 && r.state().phase == Phase::PreCombatMain
    });
    runner.cast(lamb).resolve();
    runner.cast(murder).target_object(lamb).resolve();
    settle(&mut runner, no_prompt);
    assert_eq!(zone(&runner, lamb), Zone::Graveyard, "reach");
    assert_eq!(
        power_toughness(&runner, big),
        (5, 5),
        "nothing is left of it"
    );
}

/// Vincent Valentine: "put a number of +1/+1 counters on Vincent Valentine equal to that
/// creature's power", as it last was on the battlefield.
#[test]
fn vincent_valentine_counts_the_power_the_creature_died_with() {
    let mut scenario = main_phase(2);
    let vincent = printed(&mut scenario, P0, "Vincent Valentine", Zone::Battlefield);
    let grown = scenario
        .add_creature(P1, "Grizzly Bears", 2, 2)
        .with_plus_counters(2)
        .id();
    let own = scenario.add_creature(P0, "Own Bears", 2, 2).id();
    let first = instant(&mut scenario, P0, "Murder", MURDER);
    let second = instant(&mut scenario, P0, "Murder Again", MURDER);
    let mut runner = scenario.build();
    runner.cast(first).target_object(own).resolve();
    settle(&mut runner, no_prompt);
    assert_eq!(plus_counters(&runner, vincent), 0, "an own creature");
    runner.cast(second).target_object(grown).resolve();
    settle(&mut runner, no_prompt);
    assert_eq!(plus_counters(&runner, vincent), 4);
}

/// Arwen, Weaver of Hope: "Each other creature you control enters with a number of
/// additional +1/+1 counters on it equal to Arwen's toughness." Cast, or put onto the
/// battlefield from an opponent's graveyard; not for an opponent's creature.
#[test]
fn arwen_strengthens_every_other_creature_that_enters_under_her_controller() {
    let mut scenario = main_phase(2);
    scenario
        .add_creature_from_oracle(P0, "Arwen, Weaver of Hope", 2, 1, ARWEN)
        .with_plus_counters(1);
    let cast = scenario
        .add_creature_to_hand(P0, "Grizzly Bears", 2, 2)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let stolen = scenario.add_creature_to_graveyard(P1, "Ogre", 3, 3).id();
    let theirs = scenario.add_creature_to_graveyard(P1, "Goblin", 1, 1).id();
    let reanimate = instant(
        &mut scenario,
        P0,
        "Reanimate",
        "Put target creature card from a graveyard onto the battlefield under your control.",
    );
    let regrowth = instant(
        &mut scenario,
        P0,
        "Exhume",
        "Return target creature card from a graveyard to the battlefield under its owner's control.",
    );
    let mut runner = scenario.build();
    runner.cast(cast).resolve();
    runner.cast(reanimate).target_object(stolen).resolve();
    runner.cast(regrowth).target_object(theirs).resolve();
    for id in [cast, stolen, theirs] {
        assert_eq!(zone(&runner, id), Zone::Battlefield, "reach");
    }
    assert_eq!(runner.state().objects[&stolen].controller, P0, "reach");
    assert_eq!(runner.state().objects[&theirs].controller, P1, "reach");
    assert_eq!(plus_counters(&runner, cast), 2, "cast");
    assert_eq!(plus_counters(&runner, stolen), 2, "from P1's graveyard");
    assert_eq!(plus_counters(&runner, theirs), 0, "P1's creature");
}

// ---- libraries ----

fn library(runner: &GameRunner, player: PlayerId) -> Vec<ObjectId> {
    runner.state().players[player.0 as usize]
        .library
        .iter()
        .copied()
        .collect()
}

/// Sunforger: "Search your library for a red or white instant card with mana value 4 or
/// less and cast that card without paying its mana cost. Then shuffle."
#[test]
fn sunforger_casts_a_small_red_or_white_instant_from_the_library() {
    let mut scenario = main_phase(2);
    fund(&mut scenario, P0);
    let forger = printed(&mut scenario, P0, "Sunforger", Zone::Battlefield);
    let bear = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let mut card = |name: &str, is_instant, color, generic| {
        scenario
            .add_spell_to_library_top(P0, name, is_instant)
            .from_oracle_text("You gain 3 life.")
            .with_mana_cost(ManaCost::Cost {
                shards: vec![color],
                generic,
            })
            .id()
    };
    let red = card("Red Four", true, ManaCostShard::Red, 3);
    let white = card("White One", true, ManaCostShard::White, 0);
    card("Red Five", true, ManaCostShard::Red, 4);
    card("Blue One", true, ManaCostShard::Blue, 0);
    card("Red Sorcery", false, ManaCostShard::Red, 0);
    let mut runner = scenario.build();
    runner.activate(forger, 1).target_object(bear).resolve();
    assert_eq!(
        runner.state().objects[&forger].attached_to,
        Some(AttachTarget::Object(bear)),
        "reach"
    );
    activate(&mut runner, forger, 0);
    settle(&mut runner, |prompt| match prompt {
        WaitingFor::SearchChoice { cards, .. } => {
            let mut offered = cards.to_vec();
            offered.sort();
            assert_eq!(offered, [red, white], "red or white, instant, at most four");
            GameAction::SelectCards { cards: vec![red] }
        }
        other => panic!("unexpected prompt {other:?}"),
    });
    assert_eq!(runner.life(P0), 23, "Red Four was cast without its cost");
    assert_eq!(zone(&runner, red), Zone::Graveyard);
    assert_eq!(zone(&runner, white), Zone::Library);
    assert_eq!(
        runner.state().objects[&forger].attached_to,
        None,
        "the cost"
    );
}

/// Zur the Enchanter: "search your library for an enchantment card with mana value 3 or
/// less, put it onto the battlefield, then shuffle."
#[test]
fn zur_fetches_only_a_small_enchantment() {
    let mut scenario = main_phase(2);
    let zur = printed(&mut scenario, P0, "Zur the Enchanter", Zone::Battlefield);
    let mut card = |name: &str, enchantment: bool, generic| {
        let mut card = scenario.add_spell_to_library_top(P0, name, false);
        card.with_mana_cost(ManaCost::generic(generic));
        if enchantment {
            card.as_enchantment();
        }
        card.id()
    };
    let three = card("Three", true, 3);
    card("Four", true, 4);
    card("Sorcery", false, 1);
    let mut runner = scenario.build();
    to_attackers(&mut runner);
    runner
        .declare_attackers(&[(zur, AttackTarget::Player(P1))])
        .expect("Zur attacks");
    settle(&mut runner, |prompt| match prompt {
        WaitingFor::OptionalEffectChoice { .. } => {
            GameAction::DecideOptionalEffect { accept: true }
        }
        WaitingFor::SearchChoice { cards, .. } => {
            assert_eq!(cards.to_vec(), [three]);
            GameAction::SelectCards { cards: vec![three] }
        }
        other => panic!("unexpected prompt {other:?}"),
    });
    assert_eq!(zone(&runner, three), Zone::Battlefield);
    assert_eq!(runner.state().objects[&three].controller, P0);
}

/// Atraxa, Grand Unifier: one card per card type to the hand, the rest "on the bottom of
/// your library in a random order".
#[test]
fn atraxa_takes_one_card_per_type_and_buries_the_rest_in_random_order() {
    let mut orders = std::collections::HashSet::new();
    for seed in 0..4 {
        let mut scenario = GameScenario::new_n_player(2, seed);
        scenario.at_phase(Phase::PreCombatMain);
        fund(&mut scenario, P0);
        let bottom = scenario.add_card_to_library_top(P0, "Below The Ten");
        let mut top = Vec::new();
        for index in 0..8 {
            top.push(
                scenario
                    .add_creature_to_library_top(P0, &format!("Creature {index}"), 1, 1)
                    .id(),
            );
        }
        let land = scenario.add_land_to_library_top(P0, "Some Land").id();
        let instant = scenario
            .add_spell_to_library_top(P0, "Some Instant", true)
            .id();
        let atraxa = printed(&mut scenario, P0, "Atraxa, Grand Unifier", Zone::Hand);
        let mut runner = scenario.build();
        runner.cast(atraxa).commit();
        settle(&mut runner, |prompt| match prompt {
            WaitingFor::ChooseFromZoneChoice { cards, .. } => {
                assert_eq!(cards.len(), 10, "ten revealed cards");
                GameAction::SelectCards {
                    cards: vec![top[0], land, instant],
                }
            }
            other => panic!("unexpected prompt {other:?}"),
        });
        for id in [top[0], land, instant] {
            assert_eq!(zone(&runner, id), Zone::Hand);
        }
        let library = library(&runner, P0);
        assert_eq!(library[0], bottom, "the rest went below it");
        let mut rest = library[1..].to_vec();
        assert_eq!(rest.len(), 7);
        orders.insert(rest.iter().map(|id| id.0 - bottom.0).collect::<Vec<_>>());
        rest.sort();
        assert_eq!(rest, top[1..], "the rest, and nothing else");
    }
    assert!(
        orders.len() > 1,
        "the same order for every seed: {orders:?}"
    );
}

/// Cosmic Cube: the six cards it looks at, one spell up to the greatest attacking power,
/// "the rest on the bottom of your library in a random order".
#[test]
fn cosmic_cube_casts_one_small_spell_and_buries_the_other_five() {
    let mut scenario = main_phase(2);
    printed(&mut scenario, P0, "Cosmic Cube", Zone::Battlefield);
    let bear = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let below = scenario.add_card_to_library_top(P0, "Below The Six");
    let mut looked_at = Vec::new();
    for (index, generic) in [2, 3, 5, 5, 5, 5].into_iter().enumerate() {
        looked_at.push(
            scenario
                .add_creature_to_library_top(P0, &format!("Creature {index}"), 1, 1)
                .with_mana_cost(ManaCost::generic(generic))
                .id(),
        );
    }
    let two = looked_at[0];
    let mut runner = scenario.build();
    to_attackers(&mut runner);
    runner
        .declare_attackers(&[(bear, AttackTarget::Player(P1))])
        .expect("a 2-power attacker");
    settle(&mut runner, |prompt| match prompt {
        WaitingFor::OptionalEffectChoice { .. } => {
            GameAction::DecideOptionalEffect { accept: true }
        }
        WaitingFor::ChooseFromZoneChoice { cards, .. }
        | WaitingFor::EffectZoneChoice { cards, .. } => {
            assert_eq!(cards.to_vec(), [two], "only the spell with mana value 2");
            GameAction::SelectCards { cards: vec![two] }
        }
        other => panic!("unexpected prompt {other:?}"),
    });
    assert_eq!(zone(&runner, two), Zone::Battlefield);
    let library = library(&runner, P0);
    let below = library
        .iter()
        .position(|id| *id == below)
        .expect("still there");
    let mut buried = library[below..]
        .iter()
        .copied()
        .filter(|id| looked_at.contains(id))
        .collect::<Vec<_>>();
    buried.sort();
    assert_eq!(buried, looked_at[1..], "the other five went to the bottom");
}

/// Mnemonic Deluge: "Copy that card three times. You may cast the copies without paying
/// their mana costs."
#[test]
fn mnemonic_deluge_offers_three_copies() {
    for wanted in [3, 1] {
        let mut scenario = main_phase(2);
        fund(&mut scenario, P0);
        let deluge = printed(&mut scenario, P0, "Mnemonic Deluge", Zone::Hand);
        let gain = scenario
            .add_spell_to_graveyard(P1, "Gain", false)
            .from_oracle_text("You gain 3 life.")
            .with_mana_cost(ManaCost::generic(7))
            .id();
        let mut runner = scenario.build();
        runner.cast(deluge).target_object(gain).commit();
        let mut offers = 0;
        settle(&mut runner, |prompt| match prompt {
            WaitingFor::ChooseFromZoneChoice { cards, .. } => {
                offers += 1;
                GameAction::SelectCards {
                    cards: cards
                        .iter()
                        .copied()
                        .take(usize::from(offers <= wanted))
                        .collect(),
                }
            }
            other => panic!("unexpected prompt {other:?}"),
        });
        assert_eq!(offers, 3, "three copies are offered");
        assert_eq!(runner.life(P0), 20 + 3 * wanted);
        assert_eq!(zone(&runner, gain), Zone::Exile);
        assert_eq!(zone(&runner, deluge), Zone::Exile);
    }
}

/// Experimental Augury: "Put one of them into your hand and the rest on the bottom of your
/// library in any order. Proliferate."
#[test]
fn experimental_augury_takes_one_card_buries_the_rest_and_proliferates() {
    let mut scenario = main_phase(2);
    let bear = scenario
        .add_creature(P0, "Grizzly Bears", 2, 2)
        .with_plus_counters(1)
        .id();
    scenario.add_card_to_library_top(P0, "Below The Three");
    let three: Vec<ObjectId> = ["C", "B", "A"]
        .into_iter()
        .map(|name| scenario.add_card_to_library_top(P0, name))
        .collect();
    let augury = instant(
        &mut scenario,
        P0,
        "Experimental Augury",
        EXPERIMENTAL_AUGURY,
    );
    let mut runner = scenario.build();
    runner.cast(augury).commit();
    settle(&mut runner, |prompt| match prompt {
        WaitingFor::DigChoice { cards, .. } => {
            assert_eq!(cards.len(), 3);
            GameAction::SelectCards {
                cards: vec![three[1]],
            }
        }
        WaitingFor::ProliferateChoice { .. } => GameAction::SelectTargets {
            targets: vec![TargetRef::Object(bear)],
        },
        other => panic!("unexpected prompt {other:?}"),
    });
    assert_eq!(zone(&runner, three[1]), Zone::Hand);
    let library = library(&runner, P0);
    for rest in [three[0], three[2]] {
        assert!(
            library[library.len() - 2..].contains(&rest),
            "on the bottom"
        );
    }
    assert_eq!(plus_counters(&runner, bear), 2, "proliferated");
}

/// Laughing Jasper Flint: "Until end of turn, you may cast spells from among those cards".
/// The cards of an earlier upkeep stay in exile.
#[test]
fn jasper_flint_offers_only_the_cards_of_this_upkeep() {
    let mut scenario = main_phase(2);
    printed(
        &mut scenario,
        P0,
        "Laughing Jasper Flint",
        Zone::Battlefield,
    );
    // P1 draws a card in each of its own turns between P0's upkeeps.
    let mut top = Vec::new();
    for name in [
        "Second Exiled",
        "Second Drawn",
        "First Exiled",
        "First Drawn",
    ] {
        top.push(
            scenario
                .add_creature_to_library_top(P1, name, 1, 1)
                .with_mana_cost(ManaCost::generic(0))
                .id(),
        );
    }
    let first = top[2];
    let mut runner = scenario.build();
    let upkeep_then_main = |runner: &mut GameRunner| {
        let turn = runner.state().turn_number;
        for phase in [Phase::Upkeep, Phase::PreCombatMain] {
            for _ in 0..80 {
                if runner.state().turn_number > turn
                    && runner.state().active_player == P0
                    && runner.state().phase == phase
                    && !matches!(
                        runner.state().waiting_for,
                        WaitingFor::TriggerTargetSelection { .. }
                    )
                {
                    break;
                }
                if matches!(
                    runner.state().waiting_for,
                    WaitingFor::TriggerTargetSelection { .. }
                ) {
                    runner
                        .act(GameAction::ChooseTarget {
                            target: Some(TargetRef::Player(P1)),
                        })
                        .expect("the only opponent");
                    continue;
                }
                let now = (runner.state().phase, runner.state().turn_number);
                pass_until(runner, |r| {
                    (r.state().phase, r.state().turn_number) != now
                        || matches!(
                            r.state().waiting_for,
                            WaitingFor::TriggerTargetSelection { .. }
                        )
                });
            }
        }
    };
    let castable = |runner: &GameRunner, id: ObjectId| {
        engine::ai_support::legal_actions(runner.state())
            .iter()
            .any(|action| matches!(action, GameAction::CastSpell { object_id, .. } if *object_id == id))
    };
    upkeep_then_main(&mut runner);
    assert_eq!(
        zone(&runner, first),
        Zone::Exile,
        "reach: one outlaw, one card"
    );
    assert!(castable(&runner, first), "this turn");
    upkeep_then_main(&mut runner);
    let fresh = runner
        .state()
        .exile
        .iter()
        .copied()
        .find(|id| *id != first)
        .expect("reach: the second upkeep exiled a card");
    assert!(!castable(&runner, first), "the earlier upkeep's card");
    assert!(castable(&runner, fresh), "this upkeep's card");
}

/// Darksteel Colossus: "If Darksteel Colossus would be put into a graveyard from anywhere,
/// reveal Darksteel Colossus and shuffle it into its owner's library instead." P0 controls
/// P1's Colossus and sacrifices it; another is milled.
#[test]
fn darksteel_colossus_returns_to_its_owners_library() {
    let mut scenario = main_phase(2);
    let colossus = printed(&mut scenario, P1, "Darksteel Colossus", Zone::Battlefield);
    let milled = printed(&mut scenario, P1, "Darksteel Colossus", Zone::Library);
    let steal = instant(
        &mut scenario,
        P0,
        "Steal",
        "Gain control of target creature. Sacrifice that creature.",
    );
    let mill = instant(&mut scenario, P0, "Mill", "Target player mills ten cards.");
    let mut runner = scenario.build();
    runner.cast(steal).target_object(colossus).resolve();
    settle(&mut runner, no_prompt);
    runner.cast(mill).target_player(P1).resolve();
    settle(&mut runner, no_prompt);
    for id in [colossus, milled] {
        assert_eq!(zone(&runner, id), Zone::Library);
        assert!(library(&runner, P1).contains(&id), "its owner's library");
    }
}

// ---- spells and abilities ----

/// Stump Stomp: "Target creature you control deals damage equal to its power to target
/// creature or planeswalker you don't control." The creature is the source.
#[test]
fn stump_stomp_lets_the_own_creature_deal_the_damage() {
    let mut scenario = main_phase(2);
    let viper = scenario.add_creature(P0, "Viper", 1, 1).deathtouch().id();
    let giant = scenario.add_creature(P1, "Giant", 5, 5).id();
    let walker = scenario
        .add_planeswalker_from_oracle(P1, "Walker", "Jace", 4, "+1: Draw a card.")
        .id();
    let stomp = instant(&mut scenario, P0, "Stump Stomp", STUMP_STOMP);
    let again = instant(&mut scenario, P0, "Stump Stomp", STUMP_STOMP);
    let mut runner = scenario.build();
    runner.cast(stomp).target_objects(&[viper, giant]).resolve();
    assert_eq!(
        zone(&runner, giant),
        Zone::Graveyard,
        "one deathtouch damage"
    );
    runner
        .cast(again)
        .target_objects(&[viper, walker])
        .resolve();
    assert_eq!(
        runner.state().objects[&walker].loyalty(Reader::Outside),
        Some(3)
    );
}

/// Vines of Vastwood on P1's creature: P0's opponents can't target it, not even P1, and P0
/// still can. Kicked, it gets +4/+4.
#[test]
fn vines_of_vastwood_reads_your_opponents_from_its_caster() {
    let mut scenario = main_phase(2);
    fund(&mut scenario, P0);
    let bear = scenario.add_creature(P1, "Grizzly Bears", 2, 2).id();
    let vines = printed(&mut scenario, P0, "Vines of Vastwood", Zone::Hand);
    let growth = "Target creature gets +1/+1 until end of turn.";
    let theirs = instant(&mut scenario, P1, "Their Growth", growth);
    let mine = instant(&mut scenario, P0, "My Growth", growth);
    let mut runner = scenario.build();
    runner
        .cast(vines)
        .target_object(bear)
        .accept_optional()
        .resolve();
    assert_eq!(power_toughness(&runner, bear), (6, 6), "kicked");
    runner.cast(mine).target_object(bear).resolve();
    assert_eq!(power_toughness(&runner, bear), (7, 7), "P0 may target it");
    runner.pass_holding_team().expect("P0 passes to P1");
    let card_id = runner.state().objects[&theirs].card_id;
    let refused = runner.act(GameAction::CastSpell {
        object_id: theirs,
        card_id,
        targets: vec![bear],
        payment_mode: Default::default(),
    });
    assert!(
        refused.is_err(),
        "P1 is an opponent of the caster: {refused:?}"
    );
}

/// Vizkopa Guildmage: "Whenever you gain life this turn, each opponent loses that much
/// life." Once per activation, and not next turn.
#[test]
fn vizkopa_guildmages_drain_ends_with_the_turn() {
    let mut scenario = main_phase(3);
    fund(&mut scenario, P0);
    let mage = printed(&mut scenario, P0, "Vizkopa Guildmage", Zone::Battlefield);
    let now = instant(&mut scenario, P0, "Gain Two", "You gain 2 life.");
    let later = instant(&mut scenario, P0, "Gain Two Later", "You gain 2 life.");
    let mut runner = scenario.build();
    for _ in 0..2 {
        activate(&mut runner, mage, 1);
        settle(&mut runner, no_prompt);
    }
    runner.cast(now).resolve();
    settle(&mut runner, no_prompt);
    assert_eq!((runner.life(P1), runner.life(P2)), (16, 16), "twice two");
    let turn = runner.state().turn_number;
    pass_until(&mut runner, |r| r.state().turn_number > turn);
    pass_until(&mut runner, |r| {
        r.state().active_player == P0 && r.state().phase == Phase::PreCombatMain
    });
    runner.cast(later).resolve();
    settle(&mut runner, no_prompt);
    assert_eq!(runner.life(P0), 24, "reach");
    assert_eq!((runner.life(P1), runner.life(P2)), (16, 16));
}

/// Last Chance: "Take an extra turn after this one. At the beginning of that turn's end
/// step, you lose the game."
#[test]
fn last_chance_loses_the_game_in_the_extra_turns_end_step() {
    let mut scenario = main_phase(3);
    let chance = instant(&mut scenario, P0, "Last Chance", LAST_CHANCE);
    let mut runner = scenario.build();
    runner.cast(chance).resolve();
    let turn = runner.state().turn_number;
    pass_until(&mut runner, |r| r.state().turn_number > turn);
    assert_eq!(runner.state().active_player, P0, "the extra turn");
    assert!(
        !runner.state().players[0].is_eliminated,
        "not in the first end step"
    );
    pass_until(&mut runner, |r| {
        r.state().players[0].is_eliminated
            || r.state().phase == Phase::Cleanup
            || r.state().active_player != P0
    });
    assert!(runner.state().players[0].is_eliminated);
    assert_eq!(runner.state().turn_number, turn + 1, "in the extra turn");
}

/// Demonic Junker: "If a creature you controlled was destroyed this way, put two +1/+1
/// counters on this Vehicle." Who controlled the creature counts, not whose card it is.
#[test]
fn demonic_junker_counts_the_creature_its_controller_controlled() {
    for (owner, controller, counters) in [(P0, P0, 2), (P1, P0, 2), (P0, P1, 0), (P1, P1, 0)] {
        let mut scenario = main_phase(2);
        fund(&mut scenario, P0);
        let junker = printed(&mut scenario, P0, "Demonic Junker", Zone::Hand);
        let bear = scenario.add_creature(owner, "Small Bear", 2, 2).id();
        let take = instant(
            &mut scenario,
            P0,
            "Take",
            "Gain control of target creature.",
        );
        let give = instant(
            &mut scenario,
            P0,
            "Give",
            "Target opponent gains control of target permanent you control.",
        );
        let mut runner = scenario.build();
        match (owner, controller) {
            (P1, P0) => drop(runner.cast(take).target_object(bear).resolve()),
            (P0, P1) => drop(
                runner
                    .cast(give)
                    .target_player(P1)
                    .target_object(bear)
                    .resolve(),
            ),
            _ => {}
        }
        let held = &runner.state().objects[&bear];
        assert_eq!((held.owner, held.controller), (owner, controller), "reach");
        runner.cast(junker).commit();
        settle(&mut runner, |prompt| match prompt {
            WaitingFor::TriggerTargetSelection { selection, .. } => GameAction::ChooseTarget {
                target: selection.current_legal_targets.first().cloned(),
            },
            other => panic!("unexpected prompt {other:?}"),
        });
        assert_eq!(zone(&runner, bear), Zone::Graveyard, "reach");
        assert_eq!(
            plus_counters(&runner, junker),
            counters,
            "card of {owner:?}, controlled by {controller:?}"
        );
    }
}

// ---- round 3: the rows that go ----

const ZOMBIE_MASTER: &str = "Other Zombie creatures have swampwalk. (They can't be blocked as long as defending player controls a Swamp.)\nOther Zombies have \"{B}: Regenerate this permanent.\"";
const AZCANTA: &str = "(Transforms from Search for Azcanta.)\n{T}: Add {U}.\n{2}{U}, {T}: Look at the top four cards of your library. You may reveal a noncreature, nonland card from among them and put it into your hand. Put the rest on the bottom of your library in any order.";
const GIMLIS_RECKLESS_MIGHT: &str = "Creatures you control have haste.\nFormidable — Whenever you attack, if creatures you control have total power 8 or greater, target attacking creature you control fights up to one target creature you don't control.";
const SLASH_THE_RANKS: &str = "Destroy all creatures and planeswalkers except for commanders.";
const NICOL_BOLAS: &str = "[+2]: Target opponent exiles cards from the top of their library until they exile a nonland card. Until end of turn, you may cast that card without paying its mana cost.\n[+1]: Each opponent exiles two cards from their hand.\n[−4]: Nicol Bolas deals 7 damage to target opponent, creature an opponent controls, or planeswalker an opponent controls.\n[−12]: Exile each nonland permanent your opponents control.";
const OONAS_BLACKGUARD: &str = "Flying\nEach other Rogue creature you control enters with an additional +1/+1 counter on it.\nWhenever a creature you control with a +1/+1 counter on it deals combat damage to a player, that player discards a card.";
const THORN_MAMMOTH: &str = "Trample\nWhenever this creature or another creature you control enters, this creature fights up to one target creature you don't control.";
const WELCOME_TO: &str = "(As this Saga enters and after your draw step, add a lore counter.)\nI — For each opponent, up to one target noncreature artifact they control becomes a 0/4 Wall artifact creature with defender for as long as you control this Saga.\nII — Create a 3/3 green Dinosaur creature token with trample. It gains haste until end of turn.\nIII — Destroy all Walls. Exile this Saga, then return it to the battlefield transformed under your control.";
const NETHROI: &str = "Mutate {4}{G/W}{B}{B} (If you cast this spell for its mutate cost, put it over or under target non-Human creature you own. They mutate into the creature on top plus all abilities from under it.)\nDeathtouch, lifelink\nWhenever this creature mutates, return any number of target creature cards with total power 10 or less from your graveyard to the battlefield.";
const HADES: &str = "Vigilance\nEcho of the Lost — During your turn, you may play cards from your graveyard.\nIf a card or token would be put into your graveyard from anywhere, exile it instead.";
const VINDICATE: &str = "Destroy target permanent.";

/// Answers a trigger's target prompts with `picks` in turn and returns what each prompt
/// offered; `None` declines. Every pick has to be used.
fn settle_picking(runner: &mut GameRunner, picks: &[Option<ObjectId>]) -> Vec<Vec<ObjectId>> {
    let mut offered: Vec<Vec<ObjectId>> = Vec::new();
    settle(runner, |prompt| match prompt {
        WaitingFor::TriggerTargetSelection { selection, .. } => {
            offered.push(
                selection
                    .current_legal_targets
                    .iter()
                    .filter_map(|target| match target {
                        TargetRef::Object(id) => Some(*id),
                        TargetRef::Player(_) => None,
                    })
                    .collect(),
            );
            let pick = picks
                .get(offered.len() - 1)
                .unwrap_or_else(|| panic!("one prompt too many: {offered:?}"));
            GameAction::ChooseTarget {
                target: pick.map(TargetRef::Object),
            }
        }
        other => panic!("unexpected prompt {other:?}"),
    });
    assert_eq!(offered.len(), picks.len(), "every pick was asked for");
    offered
}

/// Zombie Master: "Other Zombies have "{B}: Regenerate this permanent."" An opponent's
/// Zombie has it, too, and its controller uses it; the Master itself hasn't.
#[test]
fn zombie_master_lets_every_other_zombie_regenerate() {
    let mut scenario = main_phase(2);
    fund(&mut scenario, P1);
    let master = scenario
        .add_creature_from_oracle(P0, "Zombie Master", 2, 3, ZOMBIE_MASTER)
        .with_subtypes(vec!["Zombie"])
        .id();
    let theirs = scenario
        .add_creature(P1, "Scathe Zombies", 2, 2)
        .with_subtypes(vec!["Zombie"])
        .id();
    let bear = scenario.add_creature(P1, "Grizzly Bears", 2, 2).id();
    let murder = instant(&mut scenario, P1, "Murder", MURDER);
    let mut runner = scenario.build();
    runner.pass_holding_team().expect("P0 passes to P1");
    let swampwalk = Keyword::Landwalk("Swamp".to_string());
    assert!(runner.state().objects[&theirs].has_keyword(&swampwalk));
    for other in [master, bear] {
        assert!(!runner.state().objects[&other].has_keyword(&swampwalk));
        assert!(runner.state().objects[&other].abilities.is_empty());
    }
    activate(&mut runner, theirs, 0);
    settle(&mut runner, no_prompt);
    runner.pass_holding_team().expect("P0 passes to P1");
    runner.cast(murder).target_object(theirs).resolve();
    let zombie = &runner.state().objects[&theirs];
    assert_eq!((zombie.zone, zombie.tapped), (Zone::Battlefield, true));
}

/// Azcanta, the Sunken Ruin: "You may reveal a noncreature, nonland card from among them
/// and put it into your hand. Put the rest on the bottom of your library in any order."
/// Only the card that is taken is shown.
#[test]
fn azcanta_shows_only_the_card_it_takes() {
    let mut scenario = main_phase(2);
    fund(&mut scenario, P0);
    let azcanta = scenario
        .add_land_from_oracle(P0, "Azcanta, the Sunken Ruin", AZCANTA)
        .id();
    let below = scenario.add_card_to_library_top(P0, "Below The Four");
    let land = scenario.add_land_to_library_top(P0, "Some Land").id();
    let second = scenario
        .add_spell_to_library_top(P0, "Second Spell", true)
        .id();
    let bear = scenario
        .add_creature_to_library_top(P0, "Grizzly Bears", 2, 2)
        .id();
    let first = scenario
        .add_spell_to_library_top(P0, "First Spell", true)
        .id();
    let mut runner = scenario.build();
    activate(&mut runner, azcanta, 1);
    let events = settle(&mut runner, |prompt| match prompt {
        WaitingFor::DigChoice {
            cards,
            selectable_cards,
            ..
        } => {
            assert_eq!(cards, &[first, bear, second, land]);
            assert_eq!(selectable_cards, &[first, second]);
            GameAction::SelectCards {
                cards: vec![second],
            }
        }
        other => panic!("unexpected prompt {other:?}"),
    });
    let shown: Vec<ObjectId> = events
        .iter()
        .filter_map(|event| match event {
            GameEvent::CardsRevealed { card_ids, .. } => Some(card_ids.clone()),
            _ => None,
        })
        .flatten()
        .collect();
    assert_eq!(shown, [second]);
    assert_eq!(zone(&runner, second), Zone::Hand);
    let library = library(&runner, P0);
    assert_eq!(library.first(), Some(&below));
    for rest in [first, bear, land] {
        assert!(
            library[library.len() - 3..].contains(&rest),
            "on the bottom"
        );
    }
}

/// Gimli's Reckless Might: with total power 8 "target attacking creature you control fights
/// up to one target creature you don't control"; with 7 nothing happens.
#[test]
fn gimlis_reckless_might_lets_an_attacker_fight_at_eight_power() {
    for (idle_power, fights) in [(3, true), (2, false)] {
        let mut scenario = main_phase(3);
        scenario.add_enchantment_from_oracle(P0, "Gimli's Reckless Might", GIMLIS_RECKLESS_MIGHT);
        let giant = scenario.add_creature(P0, "Giant", 5, 5).id();
        let idle = scenario
            .add_creature(P0, "Idle", idle_power, idle_power)
            .id();
        let theirs = scenario.add_creature(P1, "Grizzly Bears", 2, 2).id();
        let other = scenario.add_creature(P2, "Hill Giant", 3, 3).id();
        let mut runner = scenario.build();
        to_attackers(&mut runner);
        assert!(runner.state().objects[&idle].has_keyword(&Keyword::Haste));
        runner
            .declare_attackers(&[(giant, AttackTarget::Player(P1))])
            .expect("the giant attacks");
        if fights {
            let offered = settle_picking(&mut runner, &[Some(giant), Some(other)]);
            assert_eq!(offered, [vec![giant], vec![theirs, other]]);
            assert_eq!(zone(&runner, other), Zone::Graveyard);
            assert_eq!(
                runner.state().objects[&giant].damage_marked(Reader::Outside),
                3
            );
        } else {
            settle_picking(&mut runner, &[]);
            assert_eq!(zone(&runner, other), Zone::Battlefield);
        }
    }
}

/// Toph, Greatest Earthbender: "earthbend X, where X is the amount of mana spent to cast
/// her" and "Land creatures you control have double strike."
#[test]
fn toph_earthbends_the_mana_spent_and_her_lands_strike_twice() {
    let mut scenario = main_phase(2);
    fund(&mut scenario, P0);
    let [forest, mountain] =
        [ManaColor::Green, ManaColor::Red].map(|color| scenario.add_basic_land(P0, color));
    scenario.add_basic_land(P1, ManaColor::Green);
    let toph = printed(&mut scenario, P0, "Toph, Greatest Earthbender", Zone::Hand);
    let mut runner = scenario.build();
    runner.cast(toph).commit();
    let offered = settle_picking(&mut runner, &[Some(forest)]);
    assert_eq!(offered, [vec![forest, mountain]], "a land you control");
    assert_eq!(plus_counters(&runner, forest), 4, "{{2}}{{R}}{{G}}");
    assert_eq!(power_toughness(&runner, forest), (4, 4));
    for (id, twice) in [(forest, true), (toph, false)] {
        assert_eq!(
            runner.state().objects[&id].has_keyword(&Keyword::DoubleStrike),
            twice
        );
    }
}

/// Slash the Ranks: "Destroy all creatures and planeswalkers except for commanders."
#[test]
fn slash_the_ranks_spares_every_players_commander() {
    let mut scenario = main_phase(2);
    let spared = [
        scenario.add_creature(P0, "Mine", 2, 2).commander().id(),
        scenario
            .add_planeswalker_from_oracle(P1, "Theirs", "Jace", 4, "[+1]: Draw a card.")
            .commander()
            .id(),
    ];
    let destroyed = [
        scenario.add_creature(P0, "My Bear", 2, 2).id(),
        scenario.add_creature(P1, "Their Bear", 2, 2).id(),
        scenario
            .add_planeswalker_from_oracle(P1, "Walker", "Jace", 4, "[+1]: Draw a card.")
            .id(),
    ];
    let slash = scenario
        .add_spell_to_hand_from_oracle(P0, "Slash the Ranks", false, SLASH_THE_RANKS)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();
    runner.cast(slash).resolve();
    assert_eq!(spared.map(|id| zone(&runner, id)), [Zone::Battlefield; 2]);
    assert_eq!(destroyed.map(|id| zone(&runner, id)), [Zone::Graveyard; 3]);
}

/// Nicol Bolas, God-Pharaoh: "Each opponent exiles two cards from their hand." Each chooses
/// the own cards; who has fewer exiles all of them.
#[test]
fn nicol_bolas_lets_each_opponent_choose_two_cards_to_exile() {
    let mut scenario = main_phase(3);
    let bolas = scenario
        .add_planeswalker_from_oracle(P0, "Nicol Bolas, God-Pharaoh", "Bolas", 7, NICOL_BOLAS)
        .id();
    let mine = scenario.add_card_to_hand(P0, "My Card");
    let hand = ["One", "Two", "Three"].map(|name| scenario.add_card_to_hand(P1, name));
    let only = scenario.add_card_to_hand(P2, "Only Card");
    let mut runner = scenario.build();
    activate(&mut runner, bolas, 1);
    settle(&mut runner, |prompt| match prompt {
        WaitingFor::EffectZoneChoice {
            player,
            cards,
            count,
            min_count,
            ..
        } => match *player {
            P1 => {
                assert_eq!((*count, *min_count), (2, 2));
                assert!(cards.len() == 3 && hand.iter().all(|card| cards.contains(card)));
                GameAction::SelectCards {
                    cards: vec![hand[0], hand[2]],
                }
            }
            _ => {
                assert_eq!((*player, cards), (P2, &vec![only]));
                GameAction::SelectCards { cards: vec![only] }
            }
        },
        other => panic!("unexpected prompt {other:?}"),
    });
    assert_eq!(
        [hand[0], hand[1], hand[2], only, mine].map(|id| zone(&runner, id)),
        [
            Zone::Exile,
            Zone::Hand,
            Zone::Exile,
            Zone::Exile,
            Zone::Hand
        ]
    );
    assert_eq!(
        runner.state().objects[&bolas].loyalty(Reader::Outside),
        Some(8)
    );
}

/// Kami of False Hope: "Prevent all combat damage that would be dealt this turn." To
/// creatures and players, from both sides, and only combat damage.
#[test]
fn kami_of_false_hope_prevents_everybodys_combat_damage() {
    let mut scenario = main_phase(2);
    let kami = printed(&mut scenario, P0, "Kami of False Hope", Zone::Battlefield);
    let [blocked, unblocked] =
        ["Blocked", "Unblocked"].map(|name| scenario.add_creature(P0, name, 2, 2).id());
    let blocker = scenario.add_creature(P1, "Blocker", 2, 2).id();
    let shock = instant(
        &mut scenario,
        P0,
        "Shock",
        "This spell deals 2 damage to any target.",
    );
    let mut runner = scenario.build();
    activate(&mut runner, kami, 0);
    settle(&mut runner, no_prompt);
    assert_eq!(zone(&runner, kami), Zone::Graveyard, "the cost");
    to_attackers(&mut runner);
    runner
        .declare_attackers(&[
            (blocked, AttackTarget::Player(P1)),
            (unblocked, AttackTarget::Player(P1)),
        ])
        .expect("both attack");
    while !matches!(
        runner.state().waiting_for,
        WaitingFor::DeclareBlockers { .. }
    ) {
        runner.pass_holding_team().expect("priority passes");
    }
    runner
        .declare_blockers(&[(blocker, blocked)])
        .expect("one block");
    pass_until(&mut runner, |r| r.state().phase == Phase::PostCombatMain);
    assert_eq!(runner.life(P1), 20);
    for id in [blocked, blocker] {
        assert_eq!(zone(&runner, id), Zone::Battlefield);
        assert_eq!(
            runner.state().objects[&id].damage_marked(Reader::Outside),
            0
        );
    }
    runner.cast(shock).target_player(P1).resolve();
    assert_eq!(runner.life(P1), 18, "a spell's damage is dealt");
}

/// Oona's Blackguard: the Rogue that enters gets the counter, not the Blackguard, and a
/// creature with a counter that hits a player costs that player a card of their choice.
#[test]
fn oonas_blackguard_strengthens_the_entering_rogue_and_its_hit_discards() {
    let mut scenario = main_phase(3);
    let blackguard = scenario
        .add_creature_from_oracle(P0, "Oona's Blackguard", 1, 1, OONAS_BLACKGUARD)
        .with_subtypes(vec!["Faerie", "Rogue"])
        .id();
    let plain = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let [rogue, bear] = [("Fast Rogue", "Rogue"), ("Fast Bear", "Bear")].map(|(name, subtype)| {
        scenario
            .add_creature_to_hand_from_oracle(P0, name, 1, 1, "Haste")
            .with_subtypes(vec![subtype])
            .with_mana_cost(ManaCost::generic(0))
            .id()
    });
    let [kept, thrown] = ["Kept", "Thrown"].map(|name| scenario.add_card_to_hand(P1, name));
    let safe = scenario.add_card_to_hand(P2, "Safe");
    let mut runner = scenario.build();
    for id in [rogue, bear] {
        runner.cast(id).resolve();
    }
    assert_eq!(
        [rogue, bear, blackguard, plain].map(|id| plus_counters(&runner, id)),
        [1, 0, 0, 0]
    );
    to_attackers(&mut runner);
    runner
        .declare_attackers(&[
            (rogue, AttackTarget::Player(P1)),
            (plain, AttackTarget::Player(P2)),
        ])
        .expect("both attack");
    while !matches!(runner.state().waiting_for, WaitingFor::DiscardChoice { .. }) {
        match runner.state().waiting_for.clone() {
            WaitingFor::DeclareBlockers { .. } => runner.declare_blockers(&[]).map(drop),
            WaitingFor::Priority { .. } => runner.pass_holding_team().map(drop),
            other => panic!("no discard, but {other:?}"),
        }
        .expect("the combat goes on");
    }
    settle(&mut runner, |prompt| match prompt {
        WaitingFor::DiscardChoice {
            player: P1,
            count: 1,
            ..
        } => GameAction::SelectCards {
            cards: vec![thrown],
        },
        other => panic!("unexpected prompt {other:?}"),
    });
    assert_eq!(
        [kept, thrown, safe].map(|id| zone(&runner, id)),
        [Zone::Hand, Zone::Graveyard, Zone::Hand]
    );
    assert_eq!((runner.life(P1), runner.life(P2)), (18, 18));
}

/// Thorn Mammoth: "Whenever this creature or another creature you control enters, this
/// creature fights up to one target creature you don't control."
#[test]
fn thorn_mammoth_itself_fights_whenever_a_creature_enters() {
    let mut scenario = main_phase(2);
    let mammoth = scenario
        .add_creature_to_hand_from_oracle(P0, "Thorn Mammoth", 6, 6, THORN_MAMMOTH)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let [second, third] = ["Second", "Third"].map(|name| {
        scenario
            .add_creature_to_hand(P0, name, 1, 1)
            .with_mana_cost(ManaCost::generic(0))
            .id()
    });
    let [giant, bear] = [("Hill Giant", 3), ("Grizzly Bears", 2)]
        .map(|(name, size)| scenario.add_creature(P1, name, size, size).id());
    let mut runner = scenario.build();
    runner.cast(mammoth).commit();
    let offered = settle_picking(&mut runner, &[Some(giant)]);
    assert_eq!(
        offered,
        [vec![giant, bear]],
        "no creature of its controller"
    );
    assert_eq!(zone(&runner, giant), Zone::Graveyard);
    assert_eq!(
        runner.state().objects[&mammoth].damage_marked(Reader::Outside),
        3
    );

    runner.cast(second).commit();
    settle_picking(&mut runner, &[None]);
    assert_eq!(zone(&runner, bear), Zone::Battlefield, "up to one");

    runner.cast(third).commit();
    settle_picking(&mut runner, &[Some(bear)]);
    assert_eq!(zone(&runner, bear), Zone::Graveyard);
    assert_eq!(
        runner.state().objects[&mammoth].damage_marked(Reader::Outside),
        5
    );
    assert_eq!(
        runner.state().objects[&third].damage_marked(Reader::Outside),
        0
    );
}

/// Welcome to . . .: "For each opponent, up to one target noncreature artifact they control
/// becomes a 0/4 Wall artifact creature with defender for as long as you control this Saga."
#[test]
fn welcome_to_makes_walls_of_one_artifact_per_opponent_while_it_stays() {
    let mut scenario = main_phase(3);
    let saga = scenario
        .add_creature_to_hand(P0, "Welcome to . . .", 0, 0)
        .as_enchantment()
        .with_subtypes(vec!["Saga"])
        .from_oracle_text(WELCOME_TO)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let relic = |scenario: &mut GameScenario, player, name| {
        scenario
            .add_artifact_from_oracle(player, name, "{T}: Add {C}.")
            .id()
    };
    relic(&mut scenario, P0, "My Relic");
    let first = relic(&mut scenario, P1, "First Relic");
    let second = relic(&mut scenario, P1, "Second Relic");
    let third = relic(&mut scenario, P2, "Third Relic");
    let vindicate = instant(&mut scenario, P0, "Vindicate", VINDICATE);
    let mut runner = scenario.build();
    runner.cast(saga).commit();
    let offered = settle_picking(&mut runner, &[Some(second), Some(third)]);
    assert_eq!(offered, [vec![first, second], vec![third]]);
    for wall in [second, third] {
        let object = &runner.state().objects[&wall];
        for kind in [CoreType::Artifact, CoreType::Creature] {
            assert!(object.card_types.core_types.contains(&kind));
        }
        assert_eq!(object.card_types.subtypes, ["Wall"]);
        assert!(object.has_keyword(&Keyword::Defender));
        assert_eq!(power_toughness(&runner, wall), (0, 4));
    }
    let creature = |runner: &GameRunner, id: ObjectId| {
        runner.state().objects[&id]
            .card_types
            .core_types
            .contains(&CoreType::Creature)
    };
    assert!(!creature(&runner, first));
    runner.cast(vindicate).target_object(saga).resolve();
    assert_eq!(
        [second, third].map(|id| creature(&runner, id)),
        [false; 2],
        "the Saga is gone"
    );
}

/// The Omenkeel: "You may play lands from among those cards for as long as they remain
/// exiled." Also in a later turn, and without the Omenkeel.
#[test]
fn the_omenkeels_lands_stay_playable_without_it() {
    let mut scenario = main_phase(2);
    let omenkeel = printed(&mut scenario, P0, "The Omenkeel", Zone::Battlefield);
    let pilot = scenario.add_creature(P0, "Pilot", 1, 1).id();
    let spell = scenario.add_spell_to_library_top(P1, "Spell", true).id();
    let [land, other] =
        ["Land", "Other Land"].map(|name| scenario.add_land_to_library_top(P1, name).id());
    let vindicate = instant(&mut scenario, P0, "Vindicate", VINDICATE);
    let mut runner = scenario.build();
    for creature_ids in [vec![], vec![pilot]] {
        runner
            .act(GameAction::CrewVehicle {
                vehicle_id: omenkeel,
                creature_ids,
            })
            .expect("crewed");
    }
    settle(&mut runner, no_prompt);
    to_attackers(&mut runner);
    runner
        .declare_attackers(&[(omenkeel, AttackTarget::Player(P1))])
        .expect("the Omenkeel attacks");
    pass_until(&mut runner, |r| r.state().phase == Phase::PostCombatMain);
    assert_eq!(
        [spell, land, other].map(|id| zone(&runner, id)),
        [Zone::Exile; 3],
        "three damage, three cards of the player who was hit"
    );
    runner.cast(vindicate).target_object(omenkeel).resolve();
    let play = |runner: &mut GameRunner, id: ObjectId| {
        let card_id = runner.state().objects[&id].card_id;
        runner.act(GameAction::PlayLand {
            object_id: id,
            card_id,
        })
    };
    play(&mut runner, land).expect("a land at once");
    play(&mut runner, other).expect_err("one land each turn");
    let turn = runner.state().turn_number;
    pass_until(&mut runner, |r| {
        r.state().turn_number > turn + 1 && r.state().phase == Phase::PreCombatMain
    });
    assert_eq!(runner.state().active_player, P0, "reach");
    play(&mut runner, other).expect("a land in the next turn");
    assert_eq!(runner.state().objects[&other].controller, P0);
    assert_eq!(zone(&runner, spell), Zone::Exile);
}

/// Nethroi, Apex of Death: "return any number of target creature cards with total power 10
/// or less from your graveyard to the battlefield."
#[test]
fn nethroi_returns_creatures_up_to_a_total_power_of_ten() {
    let mut scenario = main_phase(2);
    fund(&mut scenario, P0);
    let host = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let nethroi = scenario
        .add_creature_to_hand(P0, "Nethroi, Apex of Death", 5, 5)
        .from_oracle_text_with_keywords(&["Mutate", "Deathtouch", "Lifelink"], NETHROI)
        .with_mana_cost(ManaCost::generic(5))
        .id();
    let dead = [("Six", 6), ("Four", 4), ("One", 1), ("Zero", 0)]
        .map(|(name, power)| scenario.add_creature_to_graveyard(P0, name, power, 3).id());
    let theirs = scenario.add_creature_to_graveyard(P1, "Theirs", 1, 1).id();
    let mut runner = scenario.build();
    runner
        .cast(nethroi)
        .casting_variant(CastingVariant::Mutate)
        .alternative_cast(AlternativeCastDecision::Alternative)
        .target_object(host)
        .commit();
    let mut offered: Vec<Vec<TargetRef>> = Vec::new();
    let picks = [Some(dead[0]), Some(dead[1]), Some(dead[3]), None];
    settle(&mut runner, |prompt| match prompt {
        WaitingFor::MutateMergeChoice { .. } => GameAction::ChooseMutateMergeSide {
            side: MergeSide::Top,
        },
        WaitingFor::TriggerTargetSelection { selection, .. } => {
            offered.push(selection.current_legal_targets.clone());
            GameAction::ChooseTarget {
                target: picks[offered.len() - 1].map(TargetRef::Object),
            }
        }
        other => panic!("unexpected prompt {other:?}"),
    });
    let has = |step: usize, id: ObjectId| offered[step].contains(&TargetRef::Object(id));
    assert!(dead.iter().all(|id| has(0, *id)), "all fit at first");
    assert!(!has(0, theirs), "your graveyard");
    assert!(has(2, dead[3]) && !has(2, dead[2]), "ten are chosen");
    assert_eq!(
        dead.map(|id| zone(&runner, id)),
        [
            Zone::Battlefield,
            Zone::Battlefield,
            Zone::Graveyard,
            Zone::Battlefield
        ]
    );
}

/// World War Hulk: "The next red or green creature spell you cast this turn can be cast
/// without paying its mana cost." Only the next one, only this turn.
#[test]
fn world_war_hulks_free_creature_is_one_and_of_this_turn() {
    for next_turn in [false, true] {
        let mut scenario = main_phase(2);
        fund(&mut scenario, P0);
        let hulk = printed(&mut scenario, P0, "World War Hulk", Zone::Hand);
        let creature = |scenario: &mut GameScenario, name, color| {
            scenario
                .add_creature_to_hand(P0, name, 7, 7)
                .with_mana_cost(ManaCost::generic(30))
                .with_color(vec![color])
                .id()
        };
        let blue = creature(&mut scenario, "Blue", ManaColor::Blue);
        let green = creature(&mut scenario, "Green", ManaColor::Green);
        let red = creature(&mut scenario, "Red", ManaColor::Red);
        let mut runner = scenario.build();
        runner.cast(hulk).resolve();
        settle(&mut runner, no_prompt);
        if next_turn {
            let turn = runner.state().turn_number;
            pass_until(&mut runner, |r| {
                r.state().turn_number > turn + 1 && r.state().phase == Phase::PreCombatMain
            });
        }
        let castable = |runner: &GameRunner| {
            [blue, green, red].map(|id| {
                GameRunner::from_state(runner.state().clone())
                    .cast(id)
                    .try_resolve()
                    .is_ok()
            })
        };
        assert_eq!(castable(&runner), [false, !next_turn, !next_turn]);
        if !next_turn {
            runner.cast(green).resolve();
            assert_eq!(zone(&runner, green), Zone::Battlefield);
            assert_eq!(castable(&runner), [false; 3], "one spell");
        }
    }
}

/// Roar of Resistance: "Whenever one or more creatures attack, you may pay {1}{R}. If you
/// do, creatures attacking your opponents and/or planeswalkers they control get +2/+0".
#[test]
fn roar_of_resistance_helps_whoever_attacks_an_opponent() {
    let mut scenario = main_phase(3);
    printed(&mut scenario, P0, "Roar of Resistance", Zone::Battlefield);
    for _ in 0..2 {
        scenario.add_basic_land(P0, ManaColor::Red);
    }
    let mine = scenario.add_creature(P0, "Mine", 2, 2).id();
    let [at_me, at_them] =
        ["At P0", "At P2"].map(|name| scenario.add_creature(P1, name, 2, 2).id());
    let walker = scenario
        .add_planeswalker_from_oracle(P2, "Walker", "Jace", 7, "[+1]: Draw a card.")
        .id();
    let mut runner = scenario.build();
    let pay = |prompt: &WaitingFor| match prompt {
        WaitingFor::OptionalEffectChoice { player: P0, .. } => {
            GameAction::DecideOptionalEffect { accept: true }
        }
        other => panic!("unexpected prompt {other:?}"),
    };
    to_attackers(&mut runner);
    runner
        .declare_attackers(&[(mine, AttackTarget::Planeswalker(walker))])
        .expect("a planeswalker is attacked");
    settle(&mut runner, pay);
    assert_eq!(power_toughness(&runner, mine), (4, 2));
    pass_until(&mut runner, |r| {
        r.state().active_player == P1
            && matches!(r.state().waiting_for, WaitingFor::DeclareAttackers { .. })
    });
    assert_eq!(power_toughness(&runner, mine), (2, 2), "until end of turn");
    // P0's lands untap in P0's own turn only.
    for land in runner.state().battlefield.clone() {
        runner.state_mut().objects.get_mut(&land).unwrap().tapped = false;
    }
    runner
        .declare_attackers(&[
            (at_me, AttackTarget::Player(P0)),
            (at_them, AttackTarget::Player(P2)),
        ])
        .expect("an opponent attacks");
    settle(&mut runner, pay);
    assert_eq!(power_toughness(&runner, at_me), (2, 2));
    assert_eq!(power_toughness(&runner, at_them), (4, 2));
}

/// Hades, Sorcerer of Eld: "If a card or token would be put into your graveyard from
/// anywhere, exile it instead." Whose graveyard it is counts, not who controls the card.
#[test]
fn hades_exiles_what_would_go_to_your_graveyard() {
    let mut scenario = main_phase(2);
    scenario.add_creature_from_oracle(P0, "Hades, Sorcerer of Eld", 6, 6, HADES);
    let borrowed = scenario
        .add_creature(P0, "My Card", 2, 2)
        .controlled_by(P1)
        .id();
    let stolen = scenario
        .add_creature(P1, "Their Card", 2, 2)
        .controlled_by(P0)
        .id();
    let wipe = instant(
        &mut scenario,
        P0,
        "Wipe",
        "Destroy all creatures with power 2 or less.",
    );
    let mill = instant(&mut scenario, P0, "Mill", "Each player mills a card.");
    let mut runner = scenario.build();
    let (my_top, their_top) = (library(&runner, P0)[0], library(&runner, P1)[0]);
    runner.cast(mill).resolve();
    runner.cast(wipe).resolve();
    assert_eq!(
        [my_top, borrowed, mill, wipe].map(|id| zone(&runner, id)),
        [Zone::Exile; 4]
    );
    assert_eq!(
        [their_top, stolen].map(|id| zone(&runner, id)),
        [Zone::Graveyard; 2]
    );
}

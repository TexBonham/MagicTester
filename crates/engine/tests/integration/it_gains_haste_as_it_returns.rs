//! CR 603.7a + CR 608.2c: "return it to the battlefield … at the beginning of your next upkeep. It
//! gains haste." The second sentence is about the object that came back and happens with the return,
//! not at once with the card in exile (ruling of Obzedat: "it has haste for as long as it remains on
//! the battlefield").

use engine::game::combat::AttackTarget;
use engine::game::keywords::has_keyword;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::ManaColor;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const OBZEDAT: &str = "When Obzedat enters, target opponent loses 2 life and you gain 2 life.\nAt the beginning of your end step, you may exile Obzedat. If you do, return it to the battlefield under its owner's control at the beginning of your next upkeep. It gains haste.";
const TEYSA: &str = "When Teysa enters, create a 1/1 white and black Spirit creature token with flying. Teysa intensifies.\nSpirits you control get +X/+0, where X is Teysa's intensity.\nAt the beginning of your end step, you may exile Teysa. If you do, at the beginning of your next upkeep, return Teysa to the battlefield under its owner's control and it gains haste.";
const SENTINEL: &str = "Starting intensity 2\nWhen this creature enters, it deals X damage to any target and you gain X life, where X is this creature's intensity. Then it intensifies.\nAt the beginning of your end step, exile this creature. At the beginning of your next upkeep, return it to the battlefield under its owner's control. It gains haste.";
const BETRAYAL: &str = "Whenever a creature you don't control dies, return it to the battlefield under your control with an additional +1/+1 counter on it at the beginning of the next end step. That creature is a black Zombie in addition to its other colors and types.";
const MURDER: &str = "Destroy target creature.";

fn board() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Library Card"; 10]);
    }
    scenario
}

/// Plays on without attacks or blocks and with this answer to every offer until that is so.
fn play_until(runner: &mut GameRunner, accept: bool, done: impl Fn(&GameRunner) -> bool) {
    for _ in 0..600 {
        if done(runner) {
            return;
        }
        let action = match runner.state().waiting_for.clone() {
            WaitingFor::OrderTriggers { triggers, .. } => GameAction::OrderTriggers {
                order: (0..triggers.len()).collect(),
            },
            WaitingFor::TriggerTargetSelection { .. } | WaitingFor::TargetSelection { .. } => {
                runner.choose_first_legal_target().expect("a target");
                continue;
            }
            WaitingFor::OptionalEffectChoice { .. } => GameAction::DecideOptionalEffect { accept },
            WaitingFor::DeclareAttackers { .. } => GameAction::DeclareAttackers {
                attacks: vec![],
                bands: vec![],
            },
            WaitingFor::DeclareBlockers { .. } => GameAction::DeclareBlockers {
                assignments: vec![],
            },
            WaitingFor::Priority { .. } => GameAction::PassPriority,
            other => panic!("unexpected prompt {other:?}"),
        };
        runner.act(action).expect("a legal answer");
    }
    panic!("never got there: {:?}", runner.state().phase);
}

fn hasty(runner: &GameRunner, id: ObjectId) -> bool {
    has_keyword(&runner.state().objects[&id], &Keyword::Haste)
}

/// P0's own attack step in a later turn than this one.
fn my_attack_after(turn: u32) -> impl Fn(&GameRunner) -> bool {
    move |runner| {
        let state = runner.state();
        state.turn_number > turn
            && state.active_player == P0
            && matches!(state.waiting_for, WaitingFor::DeclareAttackers { .. })
    }
}

#[test]
fn it_attacks_in_the_turn_it_comes_back() {
    for (name, text) in [
        ("Obzedat, Ghost Council", OBZEDAT),
        ("Teysa of the Ghost Council", TEYSA),
        ("Sundering Sentinel", SENTINEL),
    ] {
        let mut scenario = board();
        let creature = scenario.add_creature_from_oracle(P0, name, 5, 5, text).id();
        let mut runner = scenario.build();
        let turn = runner.state().turn_number;
        assert!(!hasty(&runner, creature), "{name}");

        play_until(&mut runner, true, |r| {
            r.state().objects[&creature].zone == Zone::Exile && r.state().stack.is_empty()
        });
        assert_eq!(runner.state().phase, Phase::End, "{name}");

        play_until(&mut runner, true, my_attack_after(turn));
        let object = &runner.state().objects[&creature];
        assert_eq!(object.zone, Zone::Battlefield, "{name}");
        assert_eq!(object.entered_battlefield_turn, Some(turn + 2), "{name}");
        assert!(hasty(&runner, creature), "{name}");
        runner
            .declare_attackers(&[(creature, AttackTarget::Player(P1))])
            .unwrap_or_else(|error| panic!("{name} attacks: {error:?}"));
    }
}

#[test]
fn obzedat_keeps_haste_while_it_stays() {
    let mut scenario = board();
    let obzedat = scenario
        .add_creature_from_oracle(P0, "Obzedat, Ghost Council", 5, 5, OBZEDAT)
        .id();
    let mut runner = scenario.build();
    let turn = runner.state().turn_number;
    play_until(&mut runner, true, my_attack_after(turn));
    assert!(hasty(&runner, obzedat));
    play_until(&mut runner, false, my_attack_after(turn + 2));
    assert_eq!(runner.state().objects[&obzedat].zone, Zone::Battlefield);
    assert!(hasty(&runner, obzedat));
}

#[test]
fn grave_betrayal_returns_a_black_zombie() {
    let mut scenario = board();
    scenario.add_enchantment_from_oracle(P0, "Grave Betrayal", BETRAYAL);
    let soldier = scenario
        .add_creature(P1, "Test Soldier", 2, 2)
        .with_subtypes(vec!["Soldier"])
        .with_color(vec![ManaColor::White])
        .id();
    let murder = scenario
        .add_spell_to_hand_from_oracle(P0, "Murder", true, MURDER)
        .id();
    let mut runner = scenario.build();
    runner.cast(murder).target_object(soldier).resolve();
    let dead = &runner.state().objects[&soldier];
    assert_eq!(dead.zone, Zone::Graveyard);
    assert_eq!(dead.card_types.subtypes, vec!["Soldier"]);

    play_until(&mut runner, true, |r| {
        r.state().phase == Phase::End && r.state().stack.is_empty()
    });
    let back = &runner.state().objects[&soldier];
    assert_eq!((back.zone, back.controller), (Zone::Battlefield, P0));
    assert_eq!(back.power(Reader::Outside), Some(3));
    for subtype in ["Soldier", "Zombie"] {
        assert!(back.card_types.subtypes.iter().any(|s| s == subtype));
    }
    for color in [ManaColor::White, ManaColor::Black] {
        assert!(back.color.contains(&color), "{color:?}");
    }
}

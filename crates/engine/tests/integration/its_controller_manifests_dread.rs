//! CR 701.62a + CR 608.2c: "Destroy target creature. Its controller manifests dread." The player who
//! lost the creature looks at their own library, chooses, and gets the face-down creature.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

const UNWANTED_REMAKE: &str = "Destroy target creature. Its controller manifests dread. (That player looks at the top two cards of their library, then puts one onto the battlefield face down as a 2/2 creature and the other into their graveyard. If it's a creature card, it can be turned face up any time for its mana cost.)";
const FEAR_OF_IMPOSTORS: &str = "Flash\nWhen this creature enters, counter target spell. Its controller manifests dread. (That player looks at the top two cards of their library, then puts one onto the battlefield face down as a 2/2 creature and the other into their graveyard. If it's a creature card, it can be turned face up any time for its mana cost.)";
const MANIFEST_DREAD: &str = "Manifest dread.";

/// Everybody has three cards in the library; each player's top two cards.
fn table() -> (GameScenario, [[ObjectId; 2]; 2]) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let tops = [P0, P1].map(|player| {
        ["Third", "Second", "First"].map(|name| scenario.add_card_to_library_top(player, name))
    });
    (scenario, tops.map(|[_, second, first]| [first, second]))
}

/// `player` is asked, sees exactly `cards`, and keeps the second one.
fn manifest(runner: &mut GameRunner, player: PlayerId, cards: [ObjectId; 2]) {
    for _ in 0..20 {
        match runner.state().waiting_for.clone() {
            WaitingFor::Priority { .. } => runner.act(GameAction::PassPriority).unwrap(),
            WaitingFor::ManifestDreadChoice {
                player: asked,
                cards: offered,
                ..
            } => {
                assert_eq!((asked, offered), (player, cards.to_vec()));
                runner
                    .act(GameAction::SelectCards {
                        cards: vec![cards[1]],
                    })
                    .unwrap();
                let state = runner.state();
                assert_eq!(state.objects[&cards[0]].zone, Zone::Graveyard);
                assert_eq!(state.objects[&cards[1]].zone, Zone::Battlefield);
                assert!(state.objects[&cards[1]].face_down);
                assert_eq!(state.objects[&cards[1]].controller, player);
                return;
            }
            other => panic!("unexpected question: {other:?}"),
        };
    }
    panic!("nobody manifests dread");
}

#[test]
fn whoever_lost_the_creature_manifests_dread() {
    for victim in [P0, P1] {
        let (mut scenario, tops) = table();
        let bear = scenario.add_creature(victim, "Bear", 2, 2).id();
        let spell = scenario
            .add_spell_to_hand_from_oracle(P0, "Unwanted Remake", true, UNWANTED_REMAKE)
            .id();
        let mut runner = scenario.build();
        runner.cast(spell).target_object(bear).commit();
        manifest(&mut runner, victim, tops[usize::from(victim.0)]);
        assert_eq!(runner.state().objects[&bear].zone, Zone::Graveyard);
        let other = &runner.state().players[usize::from(1 - victim.0)];
        assert_eq!(other.library.len(), 3, "the other library is untouched");
    }
}

#[test]
fn whoever_lost_the_spell_manifests_dread() {
    let (mut scenario, tops) = table();
    let elk = scenario
        .add_creature_to_hand_from_oracle(P1, "Elk", 3, 3, "Trample")
        .id();
    let fear = scenario
        .add_creature_to_hand(P0, "Fear of Impostors", 3, 2)
        .from_oracle_text_with_keywords(&["Flash"], FEAR_OF_IMPOSTORS)
        .id();
    let mut runner = scenario.build();
    let state = runner.state_mut();
    state.active_player = P1;
    state.priority_player = P1;
    state.waiting_for = WaitingFor::Priority { player: P1 };
    drop(runner.cast(elk).commit());
    runner.act(GameAction::PassPriority).unwrap();
    drop(runner.cast(fear).commit());
    for _ in 0..10 {
        match runner.state().waiting_for.clone() {
            WaitingFor::Priority { .. } => runner.act(GameAction::PassPriority).unwrap(),
            WaitingFor::TriggerTargetSelection { .. } => {
                runner.choose_first_legal_target().unwrap();
                break;
            }
            _ => break,
        };
    }
    manifest(&mut runner, P1, tops[1]);
    assert_eq!(runner.state().objects[&elk].zone, Zone::Graveyard);
}

#[test]
fn you_still_manifest_dread_yourself() {
    let (mut scenario, tops) = table();
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Dread", false, MANIFEST_DREAD)
        .id();
    let mut runner = scenario.build();
    drop(runner.cast(spell).commit());
    manifest(&mut runner, P0, tops[0]);
}

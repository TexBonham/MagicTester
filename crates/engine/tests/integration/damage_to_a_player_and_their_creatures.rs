//! CR 120.3: "deals 3 damage to target opponent and each creature they control". Only the player is
//! a target; the damage reaches that player and all of that player's creatures, and nobody else.

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

const THE_GREAT_WORK: &str = "(As this Saga enters and after your draw step, add a lore counter.)\nI — This Saga deals 3 damage to target opponent and each creature they control.\nII — Create three Treasure tokens.\nIII — Until end of turn, you may cast instant and sorcery spells from any graveyard. If a spell cast this way would be put into a graveyard, exile it instead. Exile this Saga, then return it to the battlefield (front face up).";
/// The first sentence of Chandra's Flame Wave; the search behind it isn't the point here.
const FLAME_WAVE: &str =
    "Chandra's Flame Wave deals 2 damage to target player and each creature that player controls.";
const CHANDRA: &str = "[+1]: Add {R}{R}. Chandra deals 2 damage to target player.\n[−3]: Chandra deals 3 damage to target creature or planeswalker.\n[−7]: Chandra deals 10 damage to target player and each creature and planeswalker they control.";

const P2: PlayerId = PlayerId(2);

/// Every player has two creatures; the last one of P1 can't be targeted by P0.
fn table() -> (GameScenario, [[ObjectId; 2]; 3]) {
    let mut scenario = GameScenario::new_n_player(3, 7);
    scenario.at_phase(Phase::PreCombatMain);
    let creatures = [P0, P1, P2].map(|player| {
        scenario.add_card_to_library_top(player, "Forest");
        [
            scenario.add_creature(player, "Giant", 1, 9).id(),
            scenario
                .add_creature(player, "Sprite", 1, 9)
                .hexproof()
                .id(),
        ]
    });
    (scenario, creatures)
}

fn damage(runner: &GameRunner, creatures: &[[ObjectId; 2]; 3]) -> [[u32; 2]; 3] {
    creatures.map(|pair| pair.map(|id| runner.state().objects[&id].damage_marked(Reader::Outside)))
}

fn life(runner: &GameRunner) -> [i32; 3] {
    [P0, P1, P2].map(|player| runner.life(player))
}

/// Aims at P1 when asked and lets everything resolve.
fn aim_at_p1(runner: &mut GameRunner) {
    for _ in 0..24 {
        match runner.state().waiting_for.clone() {
            WaitingFor::TriggerTargetSelection { .. } | WaitingFor::TargetSelection { .. } => {
                runner
                    .act(GameAction::SelectTargets {
                        targets: vec![TargetRef::Player(P1)],
                    })
                    .unwrap();
            }
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => return,
            WaitingFor::Priority { .. } => {
                runner.act(GameAction::PassPriority).unwrap();
            }
            other => panic!("unexpected prompt {other:?}"),
        }
    }
    panic!("the ability never resolved");
}

#[test]
fn a_saga_chapter_hits_the_opponent_and_each_of_their_creatures() {
    let (mut scenario, creatures) = table();
    let saga = scenario
        .add_creature_to_hand(P0, "The Great Work", 0, 0)
        .as_enchantment()
        .with_subtypes(vec!["Saga"])
        .from_oracle_text(THE_GREAT_WORK)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    runner.cast(saga).commit();
    aim_at_p1(&mut runner);
    assert_eq!(damage(&runner, &creatures), [[0, 0], [3, 3], [0, 0]]);
    let start = 20;
    assert_eq!(life(&runner), [start, start - 3, start]);
}

#[test]
fn a_spell_hits_the_player_and_each_creature_that_player_controls() {
    let (mut scenario, creatures) = table();
    let wave = scenario
        .add_spell_to_hand_from_oracle(P0, "Chandra's Flame Wave", false, FLAME_WAVE)
        .with_mana_cost(ManaCost::zero())
        .id();
    let mut runner = scenario.build();
    runner.cast(wave).target_player(P1).commit();
    runner.advance_until_stack_empty();
    assert_eq!(damage(&runner, &creatures), [[0, 0], [2, 2], [0, 0]]);
    assert_eq!(life(&runner), [20, 18, 20]);
}

#[test]
fn planeswalkers_are_hit_too_where_the_card_says_so() {
    let (mut scenario, creatures) = table();
    let chandra = scenario
        .add_planeswalker_from_oracle(P0, "Chandra, Bold Pyromancer", "Chandra", 7, CHANDRA)
        .id();
    let [theirs, other] = [P1, P2].map(|player| {
        scenario
            .add_planeswalker_from_oracle(player, "Test Walker", "Jace", 12, "[+1]: Draw a card.")
            .id()
    });
    let mut runner = scenario.build();
    runner
        .act(GameAction::ActivateAbility {
            source_id: chandra,
            ability_index: 2,
            payment_mode: Default::default(),
        })
        .unwrap();
    aim_at_p1(&mut runner);
    let loyalty = |id: ObjectId| runner.state().objects[&id].loyalty(Reader::Outside);
    assert_eq!((loyalty(theirs), loyalty(other)), (Some(2), Some(12)));
    assert_eq!(life(&runner), [20, 10, 20]);
    assert_eq!(damage(&runner, &creatures)[0], [0, 0]);
    assert_eq!(damage(&runner, &creatures)[2], [0, 0]);
    for id in creatures[1] {
        assert_eq!(runner.state().objects[&id].zone, Zone::Graveyard);
    }
}

/// CR 608.2f: the player and the creatures are hit by one action, so nothing of the sentence counts
/// as unread, and the cards are playable.
#[test]
fn nothing_of_these_cards_counts_as_unread() {
    let cases = [
        ("The Great Work", THE_GREAT_WORK, "Enchantment", "Saga"),
        ("Chandra, Bold Pyromancer", CHANDRA, "Planeswalker", "Chandra"),
        (
            "Chandra Nalaar",
            "[+1]: Chandra Nalaar deals 1 damage to target player or planeswalker.\n[−X]: Chandra Nalaar deals X damage to target creature.\n[−8]: Chandra Nalaar deals 10 damage to target player or planeswalker and each creature that player or that planeswalker's controller controls.",
            "Planeswalker",
            "Chandra",
        ),
        (
            "Chandra, Pyrogenius",
            "[+2]: Chandra deals 2 damage to each opponent.\n[−3]: Chandra deals 4 damage to target creature.\n[−10]: Chandra deals 6 damage to target player or planeswalker and each creature that player or that planeswalker's controller controls.",
            "Planeswalker",
            "Chandra",
        ),
        ("Chandra's Flame Wave", FLAME_WAVE, "Sorcery", ""),
        (
            "Flame Wave",
            "Flame Wave deals 4 damage to target player or planeswalker and each creature that player or that planeswalker's controller controls.",
            "Sorcery",
            "",
        ),
        (
            "Lavalanche",
            "Lavalanche deals X damage to target player or planeswalker and each creature that player or that planeswalker's controller controls.",
            "Sorcery",
            "",
        ),
        (
            "Bonfire of the Damned",
            "Bonfire of the Damned deals X damage to target player or planeswalker and each creature that player or that planeswalker's controller controls.",
            "Sorcery",
            "",
        ),
    ];
    for (name, text, card_type, subtype) in cases {
        let subtypes: Vec<String> = Some(subtype.to_string())
            .filter(|subtype| !subtype.is_empty())
            .into_iter()
            .collect();
        let parsed =
            engine::parser::parse_oracle_text(text, name, &[], &[card_type.to_string()], &subtypes);
        assert!(
            parsed.parse_warnings.is_empty(),
            "{name}: {:?}",
            parsed.parse_warnings
        );
    }
}

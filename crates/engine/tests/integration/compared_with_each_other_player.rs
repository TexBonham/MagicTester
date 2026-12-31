//! "If that player has more <something> than each other player" asks whether one named player
//! alone has the most: a tie is not enough, and at a table of three it isn't enough to have
//! more than you (Battle Angels of Tyr, Rivalry, Greener Pastures, Peer Pressure).

use engine::game::combat::AttackTarget;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::PlayerId;

const P2: PlayerId = PlayerId(2);
const TABLE: [PlayerId; 3] = [P0, P1, P2];

const BATTLE_ANGELS: &str = "Flying, myriad (Whenever this creature attacks, for each opponent other than defending player, you may create a token that's a copy of this creature that's tapped and attacking that player or a planeswalker they control. Exile the tokens at end of combat.)\nWhenever this creature deals combat damage to a player, draw a card if that player has more cards in hand than each other player. Then you create a Treasure token if that player controls more lands than each other player. Then you gain 3 life if that player has more life than each other player.";
const RIVALRY: &str = "At the beginning of each player's upkeep, if that player controls more lands than each other player, this enchantment deals 2 damage to them.";
const GREENER_PASTURES: &str = "At the beginning of each player's upkeep, if that player controls more lands than each other player, the player creates a 1/1 green Saproling creature token.";
const PEER_PRESSURE: &str = "Choose a creature type. If you control more creatures of that type than each other player, you gain control of all creatures of that type. (This effect lasts indefinitely.)";

/// One number for each player at the table.
type Table = [usize; 3];

fn table(phase: Phase) -> GameScenario {
    let mut scenario = GameScenario::new_n_player(3, 42);
    scenario.at_phase(phase);
    for player in TABLE {
        scenario.with_library_top(player, &["Library Card", "Library Card"]);
    }
    scenario
}

fn give_lands(scenario: &mut GameScenario, lands: Table) {
    for (player, count) in TABLE.into_iter().zip(lands) {
        for _ in 0..count {
            scenario.add_land(player, "Nonbasic Land");
        }
    }
}

fn on_battlefield(runner: &GameRunner, player: PlayerId, name: &str) -> usize {
    let state = runner.state();
    state
        .battlefield
        .iter()
        .filter(|id| {
            let object = &state.objects[*id];
            object.name == name && object.controller == player
        })
        .count()
}

/// Battle Angels hit P1. Returns the cards drawn, the Treasures and the life gained.
fn battle_angels(hands: Table, lands: Table, life: [i32; 3]) -> (usize, usize, i32) {
    let mut scenario = table(Phase::PreCombatMain);
    give_lands(&mut scenario, lands);
    for (index, player) in TABLE.into_iter().enumerate() {
        scenario.with_life(player, life[index]);
        for _ in 0..hands[index] {
            scenario.add_card_to_hand(player, "Hand Card");
        }
    }
    let angels = scenario
        .add_creature(P0, "Battle Angels of Tyr", 4, 4)
        .from_oracle_text_with_keywords(&["Flying", "Myriad"], BATTLE_ANGELS)
        .id();
    let mut runner = scenario.build();
    runner.advance_to_combat();
    runner
        .declare_attackers(&[(angels, AttackTarget::Player(P1))])
        .expect("the Angels attack P1");
    for _ in 0..4 {
        runner.advance_until_stack_empty();
        if matches!(
            runner.state().waiting_for,
            WaitingFor::OptionalEffectChoice { .. }
        ) {
            runner
                .act(GameAction::DecideOptionalEffect { accept: false })
                .expect("no copies from myriad");
        }
    }
    runner.combat_damage();
    runner.advance_until_stack_empty();
    assert_eq!(runner.life(P1), life[1] - 4, "the Angels hit P1");
    (
        runner.state().players[0].hand.len() - hands[0],
        on_battlefield(&runner, P0, "Treasure"),
        runner.life(P0) - life[0],
    )
}

#[test]
fn battle_angels_judge_each_sentence_by_itself() {
    // P1 leads in nothing: hands and lands are tied with P2, and P1's life drops to 16.
    assert_eq!(battle_angels([0, 2, 2], [0, 2, 2], [20, 20, 20]), (0, 0, 0));
    assert_eq!(battle_angels([0, 3, 2], [0, 2, 2], [20, 20, 20]), (1, 0, 0));
    assert_eq!(battle_angels([0, 2, 2], [1, 2, 0], [20, 20, 20]), (0, 1, 0));
    assert_eq!(battle_angels([0, 2, 2], [0, 2, 2], [20, 25, 20]), (0, 0, 3));
    assert_eq!(battle_angels([2, 3, 2], [1, 2, 1], [20, 25, 20]), (1, 1, 3));
}

/// P1's upkeep begins under an enchantment of P0.
fn upkeep_of_p1(name: &str, text: &str, lands: Table) -> GameRunner {
    let mut scenario = table(Phase::Untap);
    give_lands(&mut scenario, lands);
    scenario.add_enchantment_from_oracle(P0, name, text);
    let mut runner = scenario.build();
    let state = runner.state_mut();
    state.active_player = P1;
    state.priority_player = P1;
    state.waiting_for = WaitingFor::Priority { player: P1 };
    runner.advance_to_upkeep();
    runner.advance_until_stack_empty();
    runner
}

#[test]
fn rivalry_hurts_only_the_player_with_the_most_lands() {
    for (lands, life) in [
        ([1, 3, 2], [20, 18, 20]),
        ([1, 3, 3], [20, 20, 20]),
        ([4, 3, 0], [20, 20, 20]),
    ] {
        let runner = upkeep_of_p1("Rivalry", RIVALRY, lands);
        assert_eq!(TABLE.map(|player| runner.life(player)), life, "{lands:?}");
    }
}

#[test]
fn greener_pastures_gives_the_saproling_to_the_player_with_the_most_lands() {
    for (lands, saprolings) in [([1, 3, 2], [0, 1, 0]), ([1, 3, 3], [0, 0, 0])] {
        let runner = upkeep_of_p1("Greener Pastures", GREENER_PASTURES, lands);
        assert_eq!(
            TABLE.map(|player| on_battlefield(&runner, player, "Saproling")),
            saprolings,
            "{lands:?}"
        );
    }
}

/// How many Goblins P0 controls after Peer Pressure for Goblins.
fn peer_pressure(goblins: Table) -> usize {
    let mut scenario = table(Phase::PreCombatMain);
    for (player, count) in TABLE.into_iter().zip(goblins) {
        for _ in 0..count {
            scenario
                .add_creature(player, "Goblin", 1, 1)
                .with_subtypes(vec!["Goblin"]);
        }
        // Creatures of other types don't count.
        for _ in 0..3 {
            scenario
                .add_creature(player, "Bear", 2, 2)
                .with_subtypes(vec!["Bear"]);
        }
    }
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Peer Pressure", false, PEER_PRESSURE)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();
    runner.state_mut().all_creature_types = vec!["Bear".to_string(), "Goblin".to_string()];
    runner.cast(spell).choose_option("Goblin").resolve();
    assert!(runner.state().stack.is_empty(), "Peer Pressure resolved");
    assert_eq!(on_battlefield(&runner, P0, "Bear"), 3);
    on_battlefield(&runner, P0, "Goblin")
}

#[test]
fn peer_pressure_needs_the_most_creatures_of_the_type() {
    assert_eq!(peer_pressure([2, 1, 1]), 4);
    assert_eq!(peer_pressure([1, 1, 1]), 1);
    assert_eq!(peer_pressure([1, 0, 2]), 1);
}

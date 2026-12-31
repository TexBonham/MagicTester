//! "For each player being attacked", "the number of opponents being attacked": every player that a
//! creature is attacking, once. Attacking a planeswalker isn't attacking its controller (ruling on
//! Commander Liara Portyr).

use engine::game::combat::AttackTarget;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;

const P2: PlayerId = PlayerId(2);
const APOTHECARY: &str = "Vigilance\nWhenever you attack, you create a Food token for each player being attacked. (It's an artifact with \"{2}, {T}, Sacrifice this token: You gain 3 life.\")\n{W}, {T}, Tap X untapped Foods you control: Create X 1/1 white Human creature tokens.";
const STRANDCATCHER: &str = "Flying\nWhenever you attack, surveil X, where X is the number of opponents being attacked.\nAt the beginning of each end step, if three or more cards were put into your graveyard from anywhere other than the battlefield this turn, draw a card.";
const PACK_ATTACK: &str = "Attacking creatures get +X/+0 until end of turn, where X is the number of players being attacked.\nDraw a card.";
const JACE: &str = "[+2]: Each player draws a card.\n[\u{2212}1]: Target player draws a card.\n[\u{2212}10]: Target player mills twenty cards.";

/// Three players; P0 has `card` and two creatures that can attack, P2 a planeswalker.
struct Board {
    runner: GameRunner,
    bears: [ObjectId; 2],
    pack_attack: ObjectId,
    jace: ObjectId,
}

fn board(name: &str, text: &str) -> Board {
    let mut scenario = GameScenario::new_n_player(3, 42);
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1, P2] {
        scenario.with_library_top(player, &["Plains"; 6]);
    }
    scenario.add_creature_from_oracle(P0, name, 3, 3, text);
    let bears = [(); 2].map(|()| scenario.add_creature(P0, "Grizzly Bears", 2, 2).id());
    let jace = scenario
        .add_planeswalker_from_oracle(P2, "Jace Beleren", "Jace", 3, JACE)
        .id();
    let pack_attack = scenario
        .add_spell_to_hand_from_oracle(P0, "Pack Attack", true, PACK_ATTACK)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    Board {
        runner: scenario.build(),
        bears,
        pack_attack,
        jace,
    }
}

fn attack(board: &mut Board, targets: [AttackTarget; 2]) {
    board.runner.advance_to_combat();
    let attacks: Vec<_> = board.bears.into_iter().zip(targets).collect();
    board.runner.declare_attackers(&attacks).unwrap();
}

fn foods(board: &Board) -> usize {
    let names = board.runner.battlefield_names();
    names.iter().filter(|name| *name == "Food").count()
}

#[test]
fn apothecary_white_makes_a_food_for_each_player() {
    let mut both = board("Apothecary White", APOTHECARY);
    attack(
        &mut both,
        [AttackTarget::Player(P1), AttackTarget::Player(P2)],
    );
    both.runner.advance_until_stack_empty();
    assert_eq!(foods(&both), 2);

    let mut same = board("Apothecary White", APOTHECARY);
    attack(
        &mut same,
        [AttackTarget::Player(P1), AttackTarget::Player(P1)],
    );
    same.runner.advance_until_stack_empty();
    assert_eq!(foods(&same), 1, "two creatures, one player");

    let mut jace = board("Apothecary White", APOTHECARY);
    let planeswalker = AttackTarget::Planeswalker(jace.jace);
    attack(&mut jace, [AttackTarget::Player(P1), planeswalker]);
    jace.runner.advance_until_stack_empty();
    assert_eq!(foods(&jace), 1, "a planeswalker is no player");
}

#[test]
fn dimir_strandcatcher_surveils_for_each_opponent() {
    let mut board = board("Dimir Strandcatcher", STRANDCATCHER);
    attack(
        &mut board,
        [AttackTarget::Player(P1), AttackTarget::Player(P2)],
    );
    for _ in 0..3 {
        if matches!(
            board.runner.state().waiting_for,
            WaitingFor::Priority { .. }
        ) {
            board.runner.act(GameAction::PassPriority).unwrap();
        }
    }
    let WaitingFor::SurveilChoice { cards, .. } = &board.runner.state().waiting_for else {
        panic!("surveil: {:?}", board.runner.state().waiting_for);
    };
    assert_eq!(cards.len(), 2);
}

#[test]
fn pack_attack_counts_the_players_being_attacked() {
    for (second, bonus) in [(P1, 1), (P2, 2)] {
        let mut board = board("Hill Giant", "");
        attack(
            &mut board,
            [AttackTarget::Player(P1), AttackTarget::Player(second)],
        );
        let spell = board.pack_attack;
        board.runner.cast(spell).resolve();
        for bear in board.bears {
            assert_eq!(
                board.runner.state().objects[&bear].power(Reader::Outside),
                Some(2 + bonus),
                "{bonus} players are being attacked"
            );
        }
    }
}

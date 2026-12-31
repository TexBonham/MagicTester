//! "X can't be greater than ..." on a line of its own bounds the X that the caster announces:
//! the players in the game (Open the Way), the snow lands you control (Winter's Chill).

use engine::game::combat::AttackTarget;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCostShard::{self, Blue, Green, X};
use engine::types::mana::{ManaCost, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{library, settle, tapped, zone, Answers};

const OPEN_THE_WAY: &str = "X can't be greater than the number of players in the game.\nReveal cards from the top of your library until you reveal X land cards. Put those land cards onto the battlefield tapped and the rest on the bottom of your library in a random order.";
const WINTERS_CHILL: &str = "Cast this spell only during combat before blockers are declared.\nX can't be greater than the number of snow lands you control.\nChoose X target attacking creatures. For each of those creatures, its controller may pay {1} or {2}. If that player doesn't, destroy that creature at end of combat. If that player pays only {1}, prevent all combat damage that would be dealt to and dealt by that creature this combat.";

fn cost(shards: &[ManaCostShard]) -> ManaCost {
    ManaCost::Cost {
        shards: shards.to_vec(),
        generic: 0,
    }
}

fn mana(kind: ManaType, count: usize) -> Vec<ManaUnit> {
    vec![ManaUnit::new(kind, ObjectId(0), false, vec![]); count]
}

/// Player 0 starts to cast the spell and is asked for X: the lowest and the highest.
fn offered_x(runner: &mut GameRunner, spell: ObjectId) -> (u32, u32) {
    let card_id = runner.state().objects[&spell].card_id;
    runner
        .act(GameAction::CastSpell {
            object_id: spell,
            card_id,
            targets: vec![],
            payment_mode: CastPaymentMode::Auto,
        })
        .expect("the spell is cast");
    match runner.state().waiting_for {
        WaitingFor::ChooseXValue { min, max, .. } => (min, max),
        ref other => panic!("nobody asks for X: {other:?}"),
    }
}

#[test]
fn open_the_way_finds_at_most_one_land_for_each_player() {
    for players in [2, 3] {
        let mut scenario = GameScenario::new_n_player(players, 7);
        scenario.at_phase(Phase::PreCombatMain);
        let bottom = scenario.add_land_to_library_top(P0, "Forest").id();
        let second = scenario.add_land_to_library_top(P0, "Forest").id();
        let rest = scenario.add_card_to_library_top(P0, "Shock");
        let first = scenario.add_land_to_library_top(P0, "Forest").id();
        let spell = scenario
            .add_spell_to_hand_from_oracle(P0, "Open the Way", false, OPEN_THE_WAY)
            .with_mana_cost(cost(&[X, Green, Green]))
            .id();
        scenario.with_mana_pool(P0, mana(ManaType::Green, 9));
        let mut runner = scenario.build();

        assert_eq!(offered_x(&mut runner, spell), (0, u32::from(players)));
        runner
            .act(GameAction::ChooseX {
                value: u32::from(players) + 1,
            })
            .expect_err("more than there are players");
        settle(
            &mut runner,
            &mut Answers {
                x: 2,
                ..Answers::default()
            },
        );
        for land in [first, second] {
            assert_eq!(zone(&runner, land), Zone::Battlefield);
            assert!(tapped(&runner, land));
        }
        assert_eq!(library(&runner, P0), [bottom, rest]);
    }
}

/// Without the line only the mana bounds X.
#[test]
fn without_the_limit_x_is_what_the_mana_allows() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let (_, unlimited) = OPEN_THE_WAY.split_once('\n').expect("two lines");
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Open the Way", false, unlimited)
        .with_mana_cost(cost(&[X, Green, Green]))
        .id();
    scenario.with_mana_pool(P0, mana(ManaType::Green, 9));
    assert_eq!(offered_x(&mut scenario.build(), spell), (0, 7));
}

#[test]
fn winters_chill_counts_the_snow_lands() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let attackers = [(); 3].map(|()| scenario.add_vanilla(P0, 2, 2));
    for _ in 0..2 {
        scenario.add_land(P0, "Snow-Covered Island").as_snow();
    }
    scenario.add_land(P0, "Island");
    scenario.add_land(P1, "Snow-Covered Island").as_snow();
    let spell = scenario
        .add_spell_to_hand_from_oracle(P0, "Winter's Chill", true, WINTERS_CHILL)
        .with_mana_cost(cost(&[X, Blue]))
        .id();
    let mut runner = scenario.build();
    runner.advance_to_combat();
    runner
        .declare_attackers(&attackers.map(|creature| (creature, AttackTarget::Player(P1))))
        .expect("three attackers");
    for unit in mana(ManaType::Blue, 6) {
        runner.state_mut().players[0].mana_pool.add(unit);
    }
    assert_eq!(offered_x(&mut runner, spell), (0, 2));
}

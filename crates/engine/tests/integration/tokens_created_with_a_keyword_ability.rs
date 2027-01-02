//! A token created "with training", "with devour 2", "with vanishing 3" or "with flanking" had the
//! word but not the ability behind it. Those keywords work through a triggered ability or through
//! one that applies as the token enters.

use engine::game::combat::AttackTarget;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaType;
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{cast, pass_until, power_toughness, settle, zone, Answers, Table};

const DRAGON_BROODMOTHER: &str = "Flying\nAt the beginning of each upkeep, create a 1/1 red and green Dragon creature token with flying and devour 2. (As the token enters, you may sacrifice any number of creatures. It enters with twice that many +1/+1 counters on it.)";
const GIRL_IN_THE_FIREPLACE: &str = "(As this Saga enters and after your draw step, add a lore counter. Sacrifice after III.)\nI \u{2014} Create a 1/1 white Human Noble creature token with vanishing 3 and \"Prevent all damage that would be dealt to this token.\"\nII \u{2014} Create a 2/2 white Horse creature token with \"Doctors you control have horsemanship.\" (They can't be blocked except by creatures with horsemanship.)\nIII \u{2014} Whenever a creature you control deals combat damage to a player this turn, time travel.";
const MONASTERY_MENTOR: &str = "Prowess (Whenever you cast a noncreature spell, this creature gets +1/+1 until end of turn.)\nWhenever you cast a noncreature spell, create a 1/1 white Monk creature token with prowess.";

fn tokens(runner: &GameRunner, name: &str) -> Vec<ObjectId> {
    let state = runner.state();
    let named = |id: &&ObjectId| state.objects[*id].is_token && state.objects[*id].name == name;
    state.battlefield.iter().filter(named).copied().collect()
}

fn counters(runner: &GameRunner, id: ObjectId, kind: &CounterType) -> u32 {
    runner.state().objects[&id]
        .counters(Reader::Ability)
        .get(kind)
        .copied()
        .unwrap_or(0)
}

/// Torens, Fist of the Angels: the Human Soldier trains when it attacks beside a bigger creature.
#[test]
fn a_token_with_training_trains() {
    let mut table = Table::new(2);
    table.battlefield(P0, "Torens, Fist of the Angels");
    let giant = table.battlefield(P0, "Hill Giant");
    let bears = table.hand(P0, "Grizzly Bears");
    table.mana(P0, &[(ManaType::Green, 2)]);
    let mut runner = table.start();
    cast(&mut runner, bears, &mut Answers::default());
    let soldiers = tokens(&runner, "Human Soldier");
    assert_eq!(soldiers.len(), 1);
    // The token was created this turn: let it attack.
    let turn = runner.state().turn_number;
    let token = runner.state_mut().objects.get_mut(&soldiers[0]).unwrap();
    token.summoning_sick = false;
    token.entered_battlefield_turn = turn.checked_sub(1);
    runner.advance_to_combat();
    runner
        .declare_attackers(&[
            (giant, AttackTarget::Player(P1)),
            (soldiers[0], AttackTarget::Player(P1)),
        ])
        .expect("the attack");
    settle(&mut runner, &mut Answers::default());
    assert_eq!(
        counters(&runner, soldiers[0], &CounterType::Plus1Plus1),
        1,
        "one trigger, one counter"
    );
}

/// Dragon Broodmother: "As the token enters, you may sacrifice any number of creatures."
#[test]
fn a_token_with_devour_devours() {
    for eaten in [0_usize, 2] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::Untap);
        scenario.with_library_top(P0, &["Plains", "Plains"]);
        let mother =
            scenario.add_creature_from_oracle(P0, "Dragon Broodmother", 4, 4, DRAGON_BROODMOTHER);
        let mother = mother.id();
        let food: Vec<ObjectId> = (0..2)
            .map(|_| scenario.add_creature(P0, "Grizzly Bears", 2, 2).id())
            .collect();
        let theirs = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
        let mut runner = scenario.build();
        let mut answers = Answers::picking(&food[..eaten]);
        answers.accept = true;
        pass_until(&mut runner, Phase::Upkeep, &mut answers);
        settle(&mut runner, &mut answers);
        let dragons = tokens(&runner, "Dragon");
        assert_eq!(dragons.len(), 1);
        for (index, creature) in food.iter().enumerate() {
            let expected = if index < eaten {
                Zone::Graveyard
            } else {
                Zone::Battlefield
            };
            assert_eq!(zone(&runner, *creature), expected);
        }
        assert_eq!(zone(&runner, mother), Zone::Battlefield);
        assert_eq!(zone(&runner, theirs), Zone::Battlefield);
        let size = 1 + 2 * eaten as i32;
        assert_eq!(power_toughness(&runner, dragons[0]), (size, size));
        let offered: Vec<_> = answers.asked.iter().map(|asked| &asked.offered).collect();
        assert!(
            offered.iter().any(|cards| cards.contains(&food[0])),
            "the sacrifice is asked: {:?}",
            answers.asked
        );
        assert!(!offered.iter().any(|cards| cards.contains(&theirs)));
    }
}

/// The Girl in the Fireplace: the Noble enters with three time counters, loses one in each of its
/// controller's upkeeps, and is sacrificed when the last is removed.
#[test]
fn a_token_with_vanishing_vanishes() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::Draw);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Plains"; 12]);
    }
    scenario
        .add_creature(P0, "The Girl in the Fireplace", 0, 0)
        .as_enchantment()
        .with_subtypes(vec!["Saga"])
        .from_oracle_text(GIRL_IN_THE_FIREPLACE);
    let mut runner = scenario.build();
    let mut answers = Answers::yes();
    pass_until(&mut runner, Phase::PreCombatMain, &mut answers);
    settle(&mut runner, &mut answers);
    let nobles = tokens(&runner, "Human Noble");
    assert_eq!(nobles.len(), 1);
    assert_eq!(counters(&runner, nobles[0], &CounterType::Time), 3);

    let mut left = Vec::new();
    for _ in 0..3 {
        for player in [P1, P0] {
            pass_until(&mut runner, Phase::End, &mut answers);
            pass_until(&mut runner, Phase::Upkeep, &mut answers);
            assert_eq!(runner.state().active_player, player);
            settle(&mut runner, &mut answers);
        }
        left.push(
            tokens(&runner, "Human Noble")
                .first()
                .map(|noble| counters(&runner, *noble, &CounterType::Time)),
        );
    }
    assert_eq!(left, vec![Some(2), Some(1), None]);
}

/// Riftmarked Knight's suspended form leaves a Knight token with flanking.
#[test]
fn a_token_with_flanking_shrinks_its_blocker() {
    let mut table = Table::new(2);
    let knight = table.add(P0, "Riftmarked Knight", Zone::Exile);
    table.scenario.with_counter(knight, CounterType::Time, 1);
    let blocker = table.battlefield(P1, "Hill Giant");
    table.library(P0, &["Plains", "Plains"]);
    table.scenario.at_phase(Phase::Untap);
    let mut runner = table.start();
    let mut answers = Answers::default();
    pass_until(&mut runner, Phase::Upkeep, &mut answers);
    settle(&mut runner, &mut answers);
    let tokens = tokens(&runner, "Knight");
    assert_eq!(tokens.len(), 1);
    pass_until(&mut runner, Phase::PreCombatMain, &mut answers);
    runner.advance_to_combat();
    runner
        .declare_attackers(&[(tokens[0], AttackTarget::Player(P1))])
        .expect("the token has haste");
    while runner.waiting_for_kind() != "DeclareBlockers" {
        runner.act(GameAction::PassPriority).unwrap();
    }
    runner
        .declare_blockers(&[(blocker, tokens[0])])
        .expect("the block");
    while !runner.state().stack.is_empty() {
        runner.act(GameAction::PassPriority).unwrap();
    }
    assert_eq!(power_toughness(&runner, blocker), (2, 2));
}

/// Prowess already worked on tokens. It still triggers once.
#[test]
fn a_monk_of_monastery_mentor_has_one_prowess() {
    let mut table = Table::new(2);
    table
        .scenario
        .add_creature_from_oracle(P0, "Monastery Mentor", 2, 2, MONASTERY_MENTOR);
    let shocks = [table.hand(P0, "Shock"), table.hand(P0, "Shock")];
    table.mana(P0, &[(ManaType::Red, 2)]);
    let mut runner = table.start();
    for shock in shocks {
        let mut answers = Answers {
            targets: vec![TargetRef::Player(P1)],
            ..Answers::default()
        };
        cast(&mut runner, shock, &mut answers);
    }
    let mut sizes: Vec<_> = tokens(&runner, "Monk")
        .iter()
        .map(|monk| power_toughness(&runner, *monk))
        .collect();
    sizes.sort();
    assert_eq!(sizes, vec![(1, 1), (2, 2)]);
}

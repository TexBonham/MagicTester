//! "The number of times it's been cast from the command zone this game": the casts of the one
//! commander the mana was spent on. A player with two commanders has two such numbers.

use engine::game::commander::record_commander_cast;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::{CastPaymentMode, ManaChoice, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost, ManaCostShard, ManaType, ManaUnit};
use engine::types::phase::Phase;

const OPAL_PALACE: &str = "{T}: Add {C}.\n{1}, {T}: Add one mana of any color in your commander's color identity. If you spend this mana to cast your commander, it enters with a number of additional +1/+1 counters on it equal to the number of times it's been cast from the command zone this game.";
const STUDY_HALL: &str = "{T}: Add {C}.\n{1}, {T}: Add one mana of any color. When you spend this mana to cast your commander, scry X, where X is the number of times it's been cast from the command zone this game.";
const INSIGNIA: &str = "Creatures you control get +1/+1 for each time you've cast your commander from the command zone this game.";

struct Table {
    runner: GameRunner,
    land: ObjectId,
    /// Cast twice before.
    veteran: ObjectId,
    /// Never cast before.
    newcomer: ObjectId,
}

fn table(land_name: &str, land_text: &str, with: impl FnOnce(&mut GameScenario)) -> Table {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let land = scenario.add_land_from_oracle(P0, land_name, land_text).id();
    let [veteran, newcomer] = ["Anara, Wolvid Familiar", "Halana, Kessig Ranger"].map(|name| {
        let id = scenario
            .add_creature(P0, name, 2, 2)
            .as_legendary()
            .with_mana_cost(ManaCost::Cost {
                shards: vec![ManaCostShard::Green],
                generic: 0,
            })
            .with_color(vec![ManaColor::Green])
            .id();
        scenario.with_commander(id);
        id
    });
    scenario.with_library_top(P0, &["Forest"; 6]);
    with(&mut scenario);
    let mut runner = scenario.build();
    runner.state_mut().format_config.command_zone = true;
    record_commander_cast(runner.state_mut(), veteran);
    record_commander_cast(runner.state_mut(), veteran);
    Table {
        runner,
        land,
        veteran,
        newcomer,
    }
}

impl Table {
    /// Casts the commander with one green mana of the land and as much colorless as it needs.
    fn cast_with_the_land(&mut self, commander: ObjectId, tax: usize) {
        let runner = &mut self.runner;
        let colorless = ManaUnit::new(ManaType::Colorless, ObjectId(0), false, vec![]);
        let pool = &mut runner.state_mut().players[0].mana_pool;
        for _ in 0..=tax {
            pool.add(colorless.clone());
        }
        runner
            .act(GameAction::ActivateAbility {
                source_id: self.land,
                ability_index: 1,
                payment_mode: CastPaymentMode::Auto,
            })
            .expect("the land can be tapped for a colored mana");
        if matches!(
            runner.state().waiting_for,
            WaitingFor::ChooseManaColor { .. }
        ) {
            runner
                .act(GameAction::ChooseManaColor {
                    choice: ManaChoice::SingleColor(ManaType::Green),
                    count: 1,
                })
                .unwrap();
        }
        runner.cast(commander).commit();
    }

    fn counters(&self, id: ObjectId) -> u32 {
        self.runner.state().objects[&id]
            .counters(Reader::Outside)
            .get(&CounterType::Plus1Plus1)
            .copied()
            .unwrap_or(0)
    }
}

#[test]
fn a_commander_enters_with_a_counter_for_each_of_its_own_casts() {
    let mut table = table("Opal Palace", OPAL_PALACE, |_| {});
    let newcomer = table.newcomer;
    table.cast_with_the_land(newcomer, 0);
    table.runner.advance_until_stack_empty();
    assert_eq!(
        table.counters(newcomer),
        1,
        "the other commander's two casts don't count"
    );
}

#[test]
fn a_commander_cast_for_the_third_time_enters_with_three() {
    let mut table = table("Opal Palace", OPAL_PALACE, |_| {});
    let veteran = table.veteran;
    table.cast_with_the_land(veteran, 4);
    table.runner.advance_until_stack_empty();
    assert_eq!(table.counters(veteran), 3);
}

#[test]
fn scry_for_each_time_this_commander_was_cast() {
    for (veteran, tax, cards_seen) in [(false, 0, 1), (true, 4, 3)] {
        let mut table = table("Study Hall", STUDY_HALL, |_| {});
        let commander = if veteran {
            table.veteran
        } else {
            table.newcomer
        };
        table.cast_with_the_land(commander, tax);
        table.runner.resolve_top();
        let WaitingFor::ScryChoice { player, cards } = &table.runner.state().waiting_for else {
            panic!("a scry, got {:?}", table.runner.state().waiting_for);
        };
        assert_eq!((*player, cards.len()), (P0, cards_seen));
    }
}

#[test]
fn casts_of_your_commander_are_those_of_both() {
    let mut bear = None;
    let table = table("Opal Palace", OPAL_PALACE, |scenario| {
        scenario.add_enchantment_from_oracle(P0, "Commander's Insignia", INSIGNIA);
        bear = Some(scenario.add_creature(P0, "Grizzly Bears", 2, 2).id());
    });
    let Table {
        mut runner,
        newcomer,
        ..
    } = table;
    record_commander_cast(runner.state_mut(), newcomer);
    runner.state_mut().layers_dirty.mark_full();
    engine::game::layers::evaluate_layers(runner.state_mut());
    let bear = &runner.state().objects[&bear.unwrap()];
    assert_eq!(bear.power(Reader::Outside), Some(5));
}

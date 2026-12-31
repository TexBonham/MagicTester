//! "Becomes the target of a spell an opponent controls": a spell of the permanent's own
//! controller doesn't set the ability off (Tectonic Giant, Reality Smasher, Opaline Sliver,
//! Swarm Shambler); "a spell you control" is the reverse (Stormchaser Drake).

use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::zones::Zone;
use engine::types::{PlayerId, TargetRef};

const TECTONIC_GIANT: &str = "Whenever this creature attacks or becomes the target of a spell an opponent controls, choose one —\n• This creature deals 3 damage to each opponent.\n• Exile the top two cards of your library. Choose one of them. Until the end of your next turn, you may play that card.";
const REALITY_SMASHER: &str = "Trample, haste\nWhenever this creature becomes the target of a spell an opponent controls, counter that spell unless its controller discards a card.";
const OPALINE_SLIVER: &str = "All Slivers have \"Whenever this permanent becomes the target of a spell an opponent controls, you may draw a card.\"";
const SWARM_SHAMBLER: &str = "This creature enters with a +1/+1 counter on it.\nWhenever a creature you control with a +1/+1 counter on it becomes the target of a spell an opponent controls, create a 1/1 green Insect creature token.\n{1}, {T}: Put a +1/+1 counter on this creature.";
const STORMCHASER_DRAKE: &str =
    "Flying\nWhenever this creature becomes the target of a spell you control, draw a card.";
const GIANT_GROWTH: &str = "Target creature gets +3/+3 until end of turn.";

struct Board {
    runner: GameRunner,
    creature: ObjectId,
    spell: ObjectId,
}

/// P0's creature becomes the target of a Giant Growth that `caster` casts.
fn targeted_by(caster: PlayerId, add: impl FnOnce(&mut GameScenario) -> ObjectId) -> Board {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.with_library_top(P0, &["Forest", "Forest", "Forest"]);
    let creature = add(&mut scenario);
    let spell = scenario
        .add_spell_to_hand_from_oracle(caster, "Giant Growth", true, GIANT_GROWTH)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();
    if caster == P1 {
        runner
            .act(GameAction::PassPriority)
            .expect("P0 passes to P1");
    }
    // By hand: the Giant's own modal question can come before the cast hands back priority.
    let card_id = runner.state().objects[&spell].card_id;
    runner
        .act(GameAction::CastSpell {
            object_id: spell,
            card_id,
            targets: vec![],
            payment_mode: CastPaymentMode::Auto,
        })
        .expect("cast Giant Growth");
    if matches!(
        runner.state().waiting_for,
        WaitingFor::TargetSelection { .. }
    ) {
        runner
            .act(GameAction::ChooseTarget {
                target: Some(TargetRef::Object(creature)),
            })
            .expect("target the creature");
    }
    Board {
        runner,
        creature,
        spell,
    }
}

fn power(runner: &GameRunner, id: ObjectId) -> Option<i32> {
    runner.state().objects[&id].power(Reader::Outside)
}

fn giant(scenario: &mut GameScenario) -> ObjectId {
    scenario
        .add_creature_from_oracle(P0, "Tectonic Giant", 3, 4, TECTONIC_GIANT)
        .id()
}

#[test]
fn tectonic_giant_answers_an_opponents_spell() {
    let Board { mut runner, .. } = targeted_by(P1, giant);
    assert!(
        matches!(
            runner.state().waiting_for,
            WaitingFor::AbilityModeChoice { player: P0, .. }
        ),
        "P0 chooses a mode: {:?}",
        runner.state().waiting_for
    );
    runner
        .act(GameAction::SelectModes { indices: vec![0] })
        .expect("3 damage to each opponent");
    runner.advance_until_stack_empty();
    assert_eq!(runner.life(P1), 17);
}

#[test]
fn tectonic_giant_ignores_its_controllers_spell() {
    let Board {
        mut runner,
        creature,
        ..
    } = targeted_by(P0, giant);
    assert_eq!(runner.state().stack.len(), 1, "only Giant Growth waits");
    runner.advance_until_stack_empty();
    assert_eq!(power(&runner, creature), Some(6), "Giant Growth resolved");
    assert_eq!(runner.life(P1), 20);
}

/// The second mode: of the two exiled cards only the chosen one can be played.
#[test]
fn tectonic_giant_lets_its_controller_play_the_chosen_card() {
    let mut exiled = Vec::new();
    let Board { mut runner, .. } = targeted_by(P1, |scenario| {
        for name in ["Second Card", "Top Card"] {
            exiled.push(
                scenario
                    .add_creature_to_library_top(P0, name, 1, 1)
                    .with_mana_cost(ManaCost::generic(0))
                    .id(),
            );
        }
        giant(scenario)
    });
    let [second, top] = exiled[..] else {
        panic!("two cards on top of the library");
    };
    runner
        .act(GameAction::SelectModes { indices: vec![1] })
        .expect("exile the top two cards");
    runner.advance_until_stack_empty();
    assert!(matches!(
        runner.state().waiting_for,
        WaitingFor::ChooseFromZoneChoice { player: P0, .. }
    ));
    runner
        .act(GameAction::SelectCards {
            cards: vec![second],
        })
        .expect("choose the second card");
    runner.advance_until_stack_empty();

    assert!(
        runner.cast(top).try_resolve().is_err(),
        "the card that wasn't chosen stays in exile"
    );
    assert_eq!(runner.state().objects[&top].zone, Zone::Exile);
    runner.cast(second).resolve();
    assert_eq!(runner.state().objects[&second].zone, Zone::Battlefield);
}

fn smasher(scenario: &mut GameScenario) -> ObjectId {
    scenario
        .add_creature_from_oracle(P0, "Reality Smasher", 5, 5, REALITY_SMASHER)
        .id()
}

#[test]
fn reality_smasher_counters_only_an_opponents_spell() {
    let mut theirs = targeted_by(P1, smasher);
    assert_eq!(theirs.runner.state().stack.len(), 2, "the ability waits");
    theirs.runner.advance_until_stack_empty();
    if matches!(
        theirs.runner.state().waiting_for,
        WaitingFor::UnlessPayment { .. }
    ) {
        theirs
            .runner
            .act(GameAction::PayUnlessCost { pay: false })
            .expect("P1 doesn't discard");
        theirs.runner.advance_until_stack_empty();
    }
    // P1 has no card left to discard, so the spell is countered.
    assert_eq!(power(&theirs.runner, theirs.creature), Some(5));
    assert_eq!(
        theirs.runner.state().objects[&theirs.spell].zone,
        Zone::Graveyard
    );

    let mut mine = targeted_by(P0, smasher);
    assert_eq!(mine.runner.state().stack.len(), 1, "only the spell waits");
    mine.runner.advance_until_stack_empty();
    assert_eq!(power(&mine.runner, mine.creature), Some(8));
}

/// The granted ability belongs to each Sliver's controller, and "an opponent" is theirs.
#[test]
fn opaline_sliver_draws_only_for_an_opponents_spell() {
    let sliver = |scenario: &mut GameScenario| {
        scenario
            .add_creature_from_oracle(P0, "Opaline Sliver", 2, 2, OPALINE_SLIVER)
            .with_subtypes(vec!["Sliver"])
            .id()
    };
    let mut theirs = targeted_by(P1, sliver);
    assert_eq!(theirs.runner.state().stack.len(), 2, "the ability waits");
    theirs.runner.pass_both_players();
    assert!(matches!(
        theirs.runner.state().waiting_for,
        WaitingFor::OptionalEffectChoice { player: P0, .. }
    ));

    let mine = targeted_by(P0, sliver);
    assert_eq!(mine.runner.state().stack.len(), 1, "only the spell waits");
}

/// The subject's own qualifier ("with a +1/+1 counter on it") stays as well.
#[test]
fn swarm_shambler_makes_an_insect_only_for_an_opponents_spell() {
    let shambler = |counters: u32| {
        move |scenario: &mut GameScenario| {
            scenario
                .add_creature_from_oracle(P0, "Swarm Shambler", 1, 1, SWARM_SHAMBLER)
                .with_plus_counters(counters)
                .id()
        }
    };
    for (caster, counters, insects) in [(P1, 1, 1), (P0, 1, 0), (P1, 0, 0)] {
        let mut board = targeted_by(caster, shambler(counters));
        board.runner.advance_until_stack_empty();
        assert_eq!(
            board
                .runner
                .battlefield_names()
                .iter()
                .filter(|name| name.as_str() == "Insect")
                .count(),
            insects,
            "caster {caster:?}, {counters} counters"
        );
    }
}

/// The reverse restriction: "a spell you control".
#[test]
fn stormchaser_drake_draws_only_for_its_controllers_spell() {
    for (caster, cards) in [(P0, 1), (P1, 0)] {
        let mut board = targeted_by(caster, |scenario| {
            scenario
                .add_creature_from_oracle(P0, "Stormchaser Drake", 2, 1, STORMCHASER_DRAKE)
                .id()
        });
        board.runner.advance_until_stack_empty();
        assert_eq!(power(&board.runner, board.creature), Some(5));
        assert_eq!(
            board.runner.state().players[0].hand.len(),
            cards,
            "caster {caster:?}"
        );
    }
}

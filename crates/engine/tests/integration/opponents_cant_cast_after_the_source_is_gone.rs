//! "Your opponents can't cast spells this turn" binds the opponents of the player who used the
//! ability or cast the spell. It stays with them when the source goes back to its owner's
//! graveyard (a stolen Ranger-Captain of Eos) or ceases to exist (a token, a copy of a spell).

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

use crate::support::deck_play::{activate, can_cast, cast, pass_until, settle, Answers};

const RANGER_CAPTAIN: &str = "When this creature enters, you may search your library for a creature card with mana value 1 or less, reveal it, put it into your hand, then shuffle.\nSacrifice this creature: Your opponents can't cast noncreature spells this turn.";
const SILENCE: &str = "Your opponents can't cast spells this turn.";
const ACT_OF_TREASON: &str = "Gain control of target creature until end of turn. Untap that creature. It gains haste until end of turn.";
const CACKLING_COUNTERPART: &str = "Create a token that's a copy of target creature you control.\nFlashback {5}{U}{U} (You may cast this card from your graveyard for its flashback cost. Then exile it.)";
const TWINCAST: &str =
    "Copy target instant or sorcery spell. You may choose new targets for the copy.";

/// A table where every player holds an instant and a creature with flash, both for nothing.
struct Table {
    scenario: GameScenario,
    instants: Vec<ObjectId>,
    creatures: Vec<ObjectId>,
}

fn table(players: u8) -> Table {
    let mut scenario = GameScenario::new_n_player(players, 42);
    scenario.at_phase(Phase::PreCombatMain);
    let seats = || (0..players).map(PlayerId);
    for player in seats() {
        scenario.with_library_top(player, &["Plains"; 5]);
    }
    let instants = seats()
        .map(|player| spell(&mut scenario, player, "Quick Study", "Draw two cards."))
        .collect();
    let creatures = seats()
        .map(|player| {
            scenario
                .add_creature_to_hand_from_oracle(player, "Ambush Viper", 2, 1, "Flash\nDeathtouch")
                .with_mana_cost(ManaCost::zero())
                .id()
        })
        .collect();
    Table {
        scenario,
        instants,
        creatures,
    }
}

fn spell(scenario: &mut GameScenario, player: PlayerId, name: &str, text: &str) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(player, name, true, text)
        .with_mana_cost(ManaCost::zero())
        .id()
}

/// Passes priority until `player` has it.
fn hand_priority_to(runner: &mut GameRunner, player: PlayerId) {
    for _ in 0..8 {
        if runner.state().waiting_for.acting_player() == Some(player) {
            return;
        }
        runner
            .act(GameAction::PassPriority)
            .expect("priority is passed on");
    }
    panic!("{player:?} never gets priority");
}

/// Whether `player` may cast this when they next have priority.
fn may_cast(runner: &GameRunner, player: PlayerId, spell: ObjectId) -> bool {
    let mut trial = GameRunner::from_state(runner.state().clone());
    hand_priority_to(&mut trial, player);
    can_cast(&trial, spell)
}

#[test]
fn a_stolen_ranger_captain_stops_the_opponents_of_the_thief() {
    let mut table = table(2);
    let captain = table
        .scenario
        .add_creature_from_oracle(P1, "Ranger-Captain of Eos", 3, 3, RANGER_CAPTAIN)
        .id();
    let treason = spell(&mut table.scenario, P0, "Act of Treason", ACT_OF_TREASON);
    let mut runner = table.scenario.build();
    cast(&mut runner, treason, &mut Answers::targeting(&[captain]));
    assert_eq!(runner.state().objects[&captain].controller, P0);
    assert!(may_cast(&runner, P1, table.instants[1]), "before");

    activate(&mut runner, captain, 0, &mut Answers::default());
    assert_eq!(runner.state().objects[&captain].zone, Zone::Graveyard);
    assert!(!may_cast(&runner, P1, table.instants[1]));
    assert!(may_cast(&runner, P1, table.creatures[1]), "a creature");
    assert!(may_cast(&runner, P0, table.instants[0]), "the thief");

    pass_until(&mut runner, Phase::End, &mut Answers::default());
    pass_until(&mut runner, Phase::Upkeep, &mut Answers::default());
    assert!(may_cast(&runner, P1, table.instants[1]), "the next turn");
}

#[test]
fn a_token_copy_of_ranger_captain_stops_every_opponent() {
    let mut table = table(3);
    let captain = table
        .scenario
        .add_creature_from_oracle(P0, "Ranger-Captain of Eos", 3, 3, RANGER_CAPTAIN)
        .id();
    let counterpart = spell(
        &mut table.scenario,
        P0,
        "Cackling Counterpart",
        CACKLING_COUNTERPART,
    );
    let mut runner = table.scenario.build();
    cast(
        &mut runner,
        counterpart,
        &mut Answers::targeting(&[captain]),
    );
    let token = *runner
        .state()
        .battlefield
        .iter()
        .find(|id| runner.state().objects[id].is_token)
        .expect("a token copy");
    activate(&mut runner, token, 0, &mut Answers::default());
    for opponent in [1, 2] {
        let player = PlayerId(opponent);
        assert!(!may_cast(
            &runner,
            player,
            table.instants[opponent as usize]
        ));
        assert!(may_cast(
            &runner,
            player,
            table.creatures[opponent as usize]
        ));
    }
    assert!(may_cast(&runner, P0, table.instants[0]));
}

/// The copy resolves first and is gone; its controller's opponent is stopped all the same. Then
/// the first Silence stops the player who copied it.
#[test]
fn a_copied_silence_stops_the_opponents_of_its_controller() {
    let mut table = table(2);
    let silence = spell(&mut table.scenario, P0, "Silence", SILENCE);
    let twincast = spell(&mut table.scenario, P1, "Twincast", TWINCAST);
    let mut runner = table.scenario.build();
    runner
        .act(GameAction::CastSpell {
            object_id: silence,
            card_id: runner.state().objects[&silence].card_id,
            targets: vec![],
            payment_mode: Default::default(),
        })
        .expect("Silence is cast");
    hand_priority_to(&mut runner, P1);
    runner
        .act(GameAction::CastSpell {
            object_id: twincast,
            card_id: runner.state().objects[&twincast].card_id,
            targets: vec![],
            payment_mode: Default::default(),
        })
        .expect("Twincast is cast; Silence is its only target");
    assert_eq!(runner.state().stack.len(), 2);
    // Twincast resolves, then the copy.
    while runner.state().stack.len() > 1 {
        runner
            .act(GameAction::PassPriority)
            .expect("priority is passed on");
    }
    assert!(!may_cast(&runner, P0, table.instants[0]), "the copy");
    assert!(may_cast(&runner, P1, table.instants[1]));
    settle(&mut runner, &mut Answers::default());
    assert!(!may_cast(&runner, P1, table.instants[1]), "Silence itself");
}

#[test]
fn an_own_ranger_captain_works_as_before() {
    let mut table = table(2);
    let captain = table
        .scenario
        .add_creature_from_oracle(P0, "Ranger-Captain of Eos", 3, 3, RANGER_CAPTAIN)
        .id();
    let mut runner = table.scenario.build();
    activate(&mut runner, captain, 0, &mut Answers::default());
    assert!(!may_cast(&runner, P1, table.instants[1]));
    assert!(may_cast(&runner, P1, table.creatures[1]));
    assert!(may_cast(&runner, P0, table.instants[0]));
}

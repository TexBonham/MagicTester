//! "If a card you didn't control would be put into an opponent's graveyard from anywhere,
//! exile it instead" (Valgavoth, Terror Eater): the opponent's own cards go to exile, a card
//! that you controlled as it left goes to its owner's graveyard, and a token is no card.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;
use engine::types::PlayerId;

const VALGAVOTH: &str = "Flying, lifelink\nWard—Sacrifice three nonland permanents.\nIf a card you didn't control would be put into an opponent's graveyard from anywhere, exile it instead.\nDuring your turn, you may play cards exiled with Valgavoth. If you cast a spell this way, pay life equal to its mana value rather than pay its mana cost.";
const ZULAPORT_CUTTHROAT: &str = "Whenever this creature or another creature you control dies, each opponent loses 1 life and you gain 1 life.";
const SHOCK: &str = "Shock deals 2 damage to any target.";
const MURDER: &str = "Destroy target creature.";
const TOME_SCOUR: &str = "Target player mills five cards.";

fn board() -> GameScenario {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario
        .add_creature(P0, "Valgavoth, Terror Eater", 9, 9)
        .as_legendary()
        .from_oracle_text_with_keywords(&["Flying", "Lifelink", "Ward"], VALGAVOTH);
    scenario
}

fn spell(
    scenario: &mut GameScenario,
    player: PlayerId,
    name: &str,
    text: &str,
    mana_value: u32,
) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(player, name, true, text)
        .with_mana_cost(ManaCost::generic(mana_value))
        .id()
}

fn zone(runner: &GameRunner, id: ObjectId) -> Zone {
    runner.state().objects[&id].zone
}

/// P0 destroys the creature that `add` puts onto the battlefield.
fn destroyed(add: impl FnOnce(&mut GameScenario) -> ObjectId) -> (GameRunner, ObjectId) {
    let mut scenario = board();
    let creature = add(&mut scenario);
    let murder = spell(&mut scenario, P0, "Murder", MURDER, 0);
    let mut runner = scenario.build();
    runner.cast(murder).target_object(creature).resolve();
    assert_eq!(zone(&runner, murder), Zone::Graveyard, "your own card");
    (runner, creature)
}

#[test]
fn an_opponents_creature_goes_to_exile() {
    let (runner, creature) =
        destroyed(|scenario| scenario.add_creature(P1, "Grizzly Bears", 2, 2).id());
    assert_eq!(zone(&runner, creature), Zone::Exile);
}

/// You controlled it, so it goes to its owner's graveyard.
#[test]
fn an_opponents_creature_that_you_control_goes_to_the_graveyard() {
    let (runner, creature) = destroyed(|scenario| {
        scenario
            .add_creature(P1, "Grizzly Bears", 2, 2)
            .controlled_by(P0)
            .id()
    });
    assert_eq!(zone(&runner, creature), Zone::Graveyard);
}

/// A milled card is controlled by nobody, so not by you.
#[test]
fn milled_cards_go_to_exile() {
    let mut scenario = board();
    let cards: Vec<_> = (0..5)
        .map(|_| scenario.add_card_to_library_top(P1, "Forest"))
        .collect();
    let scour = spell(&mut scenario, P0, "Tome Scour", TOME_SCOUR, 0);
    let mut runner = scenario.build();
    runner.cast(scour).target_player(P1).resolve();
    for card in cards {
        assert_eq!(zone(&runner, card), Zone::Exile);
    }
}

/// A token is no card: it dies, and abilities that see it die trigger.
#[test]
fn an_opponents_token_dies() {
    for (is_token, life_lost) in [(true, 1), (false, 0)] {
        let mut scenario = board();
        scenario.add_creature_from_oracle(P1, "Zulaport Cutthroat", 1, 1, ZULAPORT_CUTTHROAT);
        let creature = scenario.add_creature(P1, "Soldier", 1, 1).id();
        let murder = spell(&mut scenario, P0, "Murder", MURDER, 0);
        let mut runner = scenario.build();
        runner
            .state_mut()
            .objects
            .get_mut(&creature)
            .unwrap()
            .is_token = is_token;
        runner.cast(murder).target_object(creature).resolve();
        runner.advance_until_stack_empty();
        assert_eq!(runner.life(P0), 20 - life_lost, "token: {is_token}");
    }
}

/// The opponent's Shock is exiled when the opponent casts it. Cast with Valgavoth's
/// permission it was yours, so it goes to its owner's graveyard and can't be cast again.
#[test]
fn an_opponents_spell_that_you_cast_from_exile_goes_to_the_graveyard() {
    let mut scenario = board();
    let shock = spell(&mut scenario, P1, "Shock", SHOCK, 1);
    scenario.with_mana_pool(
        P1,
        vec![ManaUnit::new(ManaType::Red, ObjectId(0), false, vec![])],
    );
    let mut runner = scenario.build();
    runner
        .act(GameAction::PassPriority)
        .expect("P0 passes to P1");
    runner.cast(shock).target_player(P0).resolve();
    assert_eq!(runner.life(P0), 18, "Shock resolved");
    assert_eq!(zone(&runner, shock), Zone::Exile);

    runner.cast(shock).target_player(P1).resolve();
    assert_eq!(runner.life(P0), 17, "1 life instead of the mana cost");
    assert_eq!(runner.life(P1), 18, "Shock resolved again");
    assert_eq!(zone(&runner, shock), Zone::Graveyard);
}

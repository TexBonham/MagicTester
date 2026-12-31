//! "Creatures attacking you", "a creature attacking one of your opponents": the player, not a
//! planeswalker that player controls, unless the card names planeswalkers, too.

use engine::game::combat::AttackTarget;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::phase::Phase;

const OVIYA: &str = "Each creature that's attacking one of your opponents has trample.\n{G}, {T}: You may put a creature or Vehicle card from your hand onto the battlefield. If you put an artifact onto the battlefield this way, put two +1/+1 counters on it.";
const HELLKITE: &str = "Creatures attacking your opponents have double strike.";
const ARACHNOGENESIS: &str = "Create X 1/2 green Spider creature tokens with reach, where X is the number of creatures attacking you. Prevent all combat damage that would be dealt this turn by non-Spider creatures.";
const SOUL_SNARE: &str = "{W}, Sacrifice this enchantment: Exile target creature that's attacking you or a planeswalker you control.";
const JACE: &str = "[+1]: You gain 1 life.";

/// Three attackers of P0: two at P1, one at P1's planeswalker.
fn attack(mut scenario: GameScenario) -> (GameRunner, [ObjectId; 3]) {
    scenario.at_phase(Phase::BeginCombat);
    let bears = [0, 1, 2].map(|_| scenario.add_creature(P0, "Grizzly Bears", 2, 2).id());
    let jace = scenario
        .add_planeswalker_from_oracle(P1, "Jace Beleren", "Jace", 3, JACE)
        .id();
    let mut runner = scenario.build();
    runner.advance_to_combat();
    runner
        .declare_attackers(&[
            (bears[0], AttackTarget::Player(P1)),
            (bears[1], AttackTarget::Player(P1)),
            (bears[2], AttackTarget::Planeswalker(jace)),
        ])
        .expect("the attack is legal");
    (runner, bears)
}

fn has(runner: &GameRunner, id: ObjectId, keyword: &Keyword) -> bool {
    runner.state().objects[&id].has_keyword(keyword)
}

#[test]
fn only_the_attackers_of_the_opponent_have_trample() {
    let mut scenario = GameScenario::new();
    scenario.add_creature_from_oracle(P0, "Oviya, Automech Artisan", 1, 2, OVIYA);
    let (runner, bears) = attack(scenario);
    assert_eq!(
        bears.map(|bear| has(&runner, bear, &Keyword::Trample)),
        [true, true, false]
    );
}

#[test]
fn only_the_attackers_of_the_opponents_have_double_strike() {
    let mut scenario = GameScenario::new();
    scenario.add_creature_from_oracle(P0, "Blast-Furnace Hellkite", 5, 5, HELLKITE);
    let (runner, bears) = attack(scenario);
    assert_eq!(
        bears.map(|bear| has(&runner, bear, &Keyword::DoubleStrike)),
        [true, true, false]
    );
}

#[test]
fn a_spider_for_each_creature_attacking_me_not_my_planeswalker() {
    let mut scenario = GameScenario::new();
    let arachnogenesis = scenario
        .add_spell_to_hand_from_oracle(P1, "Arachnogenesis", true, ARACHNOGENESIS)
        .id();
    let (mut runner, _) = attack(scenario);
    runner.act(GameAction::PassPriority).unwrap();
    let outcome = runner.cast(arachnogenesis).resolve();
    let spiders = outcome
        .state()
        .battlefield
        .iter()
        .filter(|id| outcome.state().objects[*id].name == "Spider")
        .count();
    assert_eq!(spiders, 2);
}

#[test]
fn a_card_that_names_the_planeswalker_reaches_its_attacker() {
    let mut scenario = GameScenario::new();
    let snare = scenario
        .add_enchantment_from_oracle(P1, "Soul Snare", SOUL_SNARE)
        .id();
    scenario.add_basic_land(P1, engine::types::mana::ManaColor::White);
    let (mut runner, bears) = attack(scenario);
    runner.act(GameAction::PassPriority).unwrap();
    runner.activate(snare, 0).target_object(bears[2]).resolve();
    assert!(!runner.state().battlefield.contains(&bears[2]));
}

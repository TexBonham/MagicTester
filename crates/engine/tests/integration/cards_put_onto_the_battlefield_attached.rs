//! CR 303.4i + CR 701.3a: "You may put an Aura or Equipment card from your hand or graveyard onto
//! the battlefield attached to Danitha." The card enters on exactly that creature and nobody is asked
//! for another host. An Aura that can't enchant it isn't offered.

use engine::game::game_object::AttachTarget;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::game::zones::move_to_zone;
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const DANITHA: &str = "First strike, vigilance, lifelink\nWhen Danitha enters, you may put an Aura or Equipment card from your hand or graveyard onto the battlefield attached to Danitha.";
const HOLY_AVENGER: &str = "Equipped creature has double strike.\nWhenever equipped creature deals combat damage, you may put an Aura card from your hand onto the battlefield attached to it.\nEquip {2}{W}";
const EVERSHRIKE: &str = "Flying\nThis creature gets +2/+2 for each Aura attached to it.\n{X}{W/B}{W/B}: Return this card from your graveyard to the battlefield. You may put an Aura card with mana value X or less from your hand onto the battlefield attached to it. If you don't, exile this creature.";
const HOLY_STRENGTH: &str = "Enchant creature\nEnchanted creature gets +1/+2.";
const PACIFISM: &str = "Enchant creature\nEnchanted creature can't attack or block.";
const WILD_GROWTH: &str = "Enchant land\nWhenever enchanted land is tapped for mana, its controller adds an additional {G}.";
const BONESPLITTER: &str = "Equipped creature gets +2/+0.\nEquip {1}";
const CURATOR: &str = "When this creature enters, you may put any number of Aura cards from your graveyard and/or hand onto the battlefield attached to it.";
const DRAKE: &str = "Flying\nWhen this creature enters, put target Aura card from a graveyard onto the battlefield under your control attached to this creature.";
const MURDER: &str = "Destroy target creature.";

fn aura(scenario: &mut GameScenario, name: &str, text: &str, mana_value: u32) -> ObjectId {
    scenario
        .add_enchantment_to_hand_from_oracle(P0, name, text)
        .with_subtypes(vec!["Aura"])
        .from_oracle_text_with_keywords(&["Enchant"], text)
        .with_mana_cost(ManaCost::generic(mana_value))
        .id()
}

fn equipment(scenario: &mut GameScenario) -> ObjectId {
    scenario
        .add_artifact_to_graveyard(P0, "Bonesplitter")
        .with_subtypes(vec!["Equipment"])
        .from_oracle_text(BONESPLITTER)
        .id()
}

/// Passes priority until P0 is asked something; `None` when the stack is empty.
fn next_question(runner: &mut GameRunner) -> Option<WaitingFor> {
    for _ in 0..60 {
        match runner.state().waiting_for.clone() {
            WaitingFor::Priority { .. } if runner.state().stack.is_empty() => return None,
            WaitingFor::Priority { .. } => runner.act(GameAction::PassPriority).unwrap(),
            other => return Some(other),
        };
    }
    panic!("the stack never emptied");
}

/// Both players pass once: the top of the stack resolves.
fn both_pass(runner: &mut GameRunner) {
    for _ in 0..2 {
        runner.act(GameAction::PassPriority).unwrap();
    }
}

/// P0 says yes; the cards offered.
fn accept(runner: &mut GameRunner) -> Vec<ObjectId> {
    match next_question(runner) {
        Some(WaitingFor::OptionalEffectChoice { player, .. }) => assert_eq!(player, P0),
        other => panic!("P0 may put a card onto the battlefield: {other:?}"),
    }
    runner
        .act(GameAction::DecideOptionalEffect { accept: true })
        .unwrap();
    match next_question(runner) {
        Some(WaitingFor::EffectZoneChoice {
            player, mut cards, ..
        }) => {
            assert_eq!(player, P0);
            cards.sort();
            cards
        }
        other => panic!("P0 chooses the card: {other:?}"),
    }
}

fn take(runner: &mut GameRunner, card: ObjectId) {
    runner
        .act(GameAction::SelectCards { cards: vec![card] })
        .unwrap();
    let question = next_question(runner);
    assert!(
        question.is_none(),
        "no other host is asked for: {question:?}"
    );
}

fn host(runner: &GameRunner, card: ObjectId) -> Option<AttachTarget> {
    let card = &runner.state().objects[&card];
    assert_eq!(card.zone, Zone::Battlefield);
    card.attached_to
}

#[test]
fn danitha_wears_the_card_she_brings() {
    for wanted in 0..3 {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        scenario.add_creature(P1, "Air Elemental", 4, 4);
        scenario.add_land(P0, "Reef");
        let danitha = scenario
            .add_creature_to_hand_from_oracle(P0, "Danitha, Benalia's Hope", 4, 4, DANITHA)
            .id();
        let strength = aura(&mut scenario, "Holy Strength", HOLY_STRENGTH, 1);
        let pacifism = aura(&mut scenario, "Pacifism", PACIFISM, 2);
        let growth = aura(&mut scenario, "Wild Growth", WILD_GROWTH, 1);
        let blade = equipment(&mut scenario);
        let mut runner = scenario.build();
        runner.cast(danitha).commit();

        let cards = [strength, pacifism, blade];
        let mut offered = cards.to_vec();
        offered.sort();
        assert_eq!(accept(&mut runner), offered, "{growth:?} enchants a land");
        let card = cards[wanted];
        take(&mut runner, card);
        assert_eq!(host(&runner, card), Some(AttachTarget::Object(danitha)));
        let she = &runner.state().objects[&danitha];
        assert_eq!(
            (
                she.power(Reader::Outside).unwrap(),
                she.toughness(Reader::Outside).unwrap()
            ),
            [(5, 6), (4, 4), (6, 4)][wanted]
        );
    }
}

#[test]
fn danitha_asks_nothing_when_no_card_can_be_put_on_her() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_land(P0, "Reef");
    let danitha = scenario
        .add_creature_to_hand_from_oracle(P0, "Danitha, Benalia's Hope", 4, 4, DANITHA)
        .id();
    let growth = aura(&mut scenario, "Wild Growth", WILD_GROWTH, 1);
    let mut runner = scenario.build();
    runner.cast(danitha).commit();
    assert!(next_question(&mut runner).is_none());
    assert_eq!(runner.state().objects[&danitha].zone, Zone::Battlefield);
    assert_eq!(runner.state().objects[&growth].zone, Zone::Hand);
}

/// CR 303.4i: with Danitha gone, an Equipment enters unattached and an Aura stays where it is.
#[test]
fn without_danitha_only_an_equipment_enters() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_creature(P1, "Air Elemental", 4, 4);
    let danitha = scenario
        .add_creature_to_hand_from_oracle(P0, "Danitha, Benalia's Hope", 4, 4, DANITHA)
        .id();
    let strength = aura(&mut scenario, "Holy Strength", HOLY_STRENGTH, 1);
    let blade = equipment(&mut scenario);
    let kill = scenario
        .add_spell_to_hand_from_oracle(P0, "Murder", true, MURDER)
        .id();
    let mut runner = scenario.build();
    runner.cast(danitha).commit();
    both_pass(&mut runner);
    assert_eq!(runner.state().stack.len(), 1, "her trigger waits");
    runner.cast(kill).target_object(danitha).commit();
    both_pass(&mut runner);
    assert_eq!(runner.state().objects[&danitha].zone, Zone::Graveyard);

    accept(&mut runner);
    take(&mut runner, blade);
    assert_eq!(host(&runner, blade), None);
    assert_eq!(runner.state().objects[&strength].zone, Zone::Hand);
}

#[test]
fn holy_avenger_dresses_the_creature_that_dealt_the_damage() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let knight = scenario.add_creature(P0, "Knight", 2, 2).id();
    scenario.add_creature(P0, "Squire", 1, 1);
    let avenger = scenario
        .add_artifact_from_oracle(P0, "Holy Avenger", HOLY_AVENGER)
        .with_subtypes(vec!["Equipment"])
        .id();
    let strength = aura(&mut scenario, "Holy Strength", HOLY_STRENGTH, 1);
    let pacifism = aura(&mut scenario, "Pacifism", PACIFISM, 2);
    let mut runner = scenario.build();
    engine::game::effects::attach::attach_to(runner.state_mut(), avenger, knight);
    runner.advance_to_combat();
    runner
        .declare_attackers(&[(knight, engine::game::combat::AttackTarget::Player(P1))])
        .unwrap();
    while matches!(runner.state().waiting_for, WaitingFor::Priority { .. }) {
        runner.act(GameAction::PassPriority).unwrap();
    }
    assert_eq!(accept(&mut runner), [strength, pacifism]);
    runner
        .act(GameAction::SelectCards {
            cards: vec![strength],
        })
        .unwrap();
    assert_eq!(host(&runner, strength), Some(AttachTarget::Object(knight)));
}

#[test]
fn evershrike_stays_with_an_aura_and_is_exiled_without() {
    for with_aura in [true, false] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain).with_mana_pool(
            P0,
            (0..4)
                .map(|_| ManaUnit::new(ManaType::White, ObjectId(0), false, vec![]))
                .collect(),
        );
        let shrike = scenario
            .add_creature_to_graveyard(P0, "Evershrike", 2, 2)
            .from_oracle_text_with_keywords(&["Flying"], EVERSHRIKE)
            .id();
        let strength = aura(&mut scenario, "Holy Strength", HOLY_STRENGTH, 2);
        let pacifism = aura(&mut scenario, "Pacifism", PACIFISM, 1);
        let dear = aura(&mut scenario, "Pacifism", PACIFISM, 3);
        let mut runner = scenario.build();
        let index = runner.state().objects[&shrike].abilities.len() - 1;
        runner
            .activate(shrike, index)
            .x(2)
            .stop_at_optional()
            .resolve();
        if with_aura {
            let offered = accept(&mut runner);
            assert_eq!(offered, [strength, pacifism], "{dear:?} costs too much");
            take(&mut runner, strength);
            assert_eq!(host(&runner, strength), Some(AttachTarget::Object(shrike)));
            let bird = &runner.state().objects[&shrike];
            assert_eq!(bird.zone, Zone::Battlefield, "an Aura was put on it");
            assert_eq!(bird.power(Reader::Outside), Some(5));
        } else {
            next_question(&mut runner);
            runner
                .act(GameAction::DecideOptionalEffect { accept: false })
                .unwrap();
            assert!(next_question(&mut runner).is_none());
            assert_eq!(runner.state().objects[&shrike].zone, Zone::Exile);
            assert_eq!(runner.state().objects[&strength].zone, Zone::Hand);
        }
    }
}

#[test]
fn any_number_of_auras_from_two_zones_go_onto_the_same_creature() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_creature(P1, "Air Elemental", 4, 4);
    let curator = scenario
        .add_creature_to_hand_from_oracle(P0, "Stormkeld Curator", 6, 6, CURATOR)
        .id();
    let strength = aura(&mut scenario, "Holy Strength", HOLY_STRENGTH, 1);
    let growth = aura(&mut scenario, "Wild Growth", WILD_GROWTH, 1);
    let pacifism = aura(&mut scenario, "Pacifism", PACIFISM, 2);
    let mut runner = scenario.build();
    move_to_zone(runner.state_mut(), pacifism, Zone::Graveyard, &mut vec![]);
    runner.cast(curator).commit();
    let offered = accept(&mut runner);
    assert_eq!(offered, [strength, pacifism], "{growth:?} enchants a land");
    runner
        .act(GameAction::SelectCards {
            cards: vec![strength, pacifism],
        })
        .unwrap();
    assert!(next_question(&mut runner).is_none());
    for card in [strength, pacifism] {
        assert_eq!(host(&runner, card), Some(AttachTarget::Object(curator)));
    }
    let giant = &runner.state().objects[&curator];
    assert_eq!(giant.power(Reader::Outside), Some(7));
}

#[test]
fn an_opponent_s_aura_enters_under_my_control_on_my_creature() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.add_creature(P1, "Air Elemental", 4, 4);
    let drake = scenario
        .add_creature_to_hand_from_oracle(P0, "Iridescent Drake", 2, 2, DRAKE)
        .id();
    let strength = scenario
        .add_enchantment_to_hand_from_oracle(P1, "Holy Strength", HOLY_STRENGTH)
        .with_subtypes(vec!["Aura"])
        .from_oracle_text_with_keywords(&["Enchant"], HOLY_STRENGTH)
        .id();
    let mut runner = scenario.build();
    move_to_zone(runner.state_mut(), strength, Zone::Graveyard, &mut vec![]);
    runner.cast(drake).commit();
    if let Some(WaitingFor::TriggerTargetSelection { .. }) = next_question(&mut runner) {
        runner
            .act(GameAction::ChooseTarget {
                target: Some(TargetRef::Object(strength)),
            })
            .unwrap();
        assert!(next_question(&mut runner).is_none());
    }
    assert_eq!(host(&runner, strength), Some(AttachTarget::Object(drake)));
    assert_eq!(runner.state().objects[&strength].controller, P0);
}

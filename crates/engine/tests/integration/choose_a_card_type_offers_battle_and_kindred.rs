//! "Choose a card type": every card type of a normal game can be chosen, battle and kindred, too
//! (ruling on Serra's Emissary: "artifact, battle, creature, enchantment, instant, kindred, land,
//! planeswalker, and sorcery").

use engine::game::casting::display_spell_cost;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::actions::GameAction;
use engine::types::card_type::CoreType;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaCost, ManaCostShard};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const EMISSARY: &str = "Flying\nAs this creature enters, choose a card type.\nYou and creatures you control have protection from the chosen card type.";
const STENN: &str = "As Stenn enters, choose a card type other than creature or land.\nSpells you cast of the chosen type cost {1} less to cast.\n{1}{W}{U}: Exile Stenn. Return it to the battlefield under its owner's control at the beginning of the next end step.";
const ARACHNE: &str = "Web-slinging {W} (You may cast this spell for {W} if you also return a tapped creature you control to its owner's hand.)\nAs Arachne enters, look at an opponent's hand, then choose a card type other than creature.\nSpells of the chosen type cost {1} more to cast.";
const KARSUS: &str = "(As a Siege enters, choose an opponent to protect it. You and others can attack it. When it's defeated, exile it, then cast it transformed.)\nWhen this Siege enters, it deals 3 damage to each creature and each planeswalker.";
const NAMELESS_INVERSION: &str = "Changeling (This card is every creature type.)\nTarget creature gets +3/-3 and loses all creature types until end of turn.";

/// Casts the creature and returns the card types that it offers.
fn offered(runner: &mut GameRunner, creature: ObjectId) -> Vec<String> {
    runner.cast(creature).commit();
    for _ in 0..4 {
        match &runner.state().waiting_for {
            WaitingFor::NamedChoice { options, .. } => return options.clone(),
            _ => {
                runner.act(GameAction::PassPriority).unwrap();
            }
        }
    }
    panic!(
        "no card type is asked for: {:?}",
        runner.state().waiting_for
    );
}

fn choose(runner: &mut GameRunner, answer: &str) {
    runner
        .act(GameAction::ChooseOption {
            choice: answer.to_string(),
        })
        .expect("the card type can be chosen");
}

#[test]
fn serras_emissary_protects_from_battles() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let mine = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let theirs = scenario.add_creature(P1, "Grizzly Bears", 2, 2).id();
    let emissary = scenario
        .add_creature_to_hand_from_oracle(P0, "Serra's Emissary", 7, 7, EMISSARY)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let karsus = scenario
        .add_siege_to_hand_from_oracle(P0, "Invasion of Karsus", KARSUS)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = scenario.build();
    assert_eq!(
        offered(&mut runner, emissary),
        [
            "Artifact",
            "Battle",
            "Creature",
            "Enchantment",
            "Instant",
            "Kindred",
            "Land",
            "Planeswalker",
            "Sorcery"
        ]
    );
    choose(&mut runner, "Battle");
    let card = runner.state_mut().objects.get_mut(&karsus).unwrap();
    card.set_defense(Some(4));
    card.base_defense = Some(4);
    drop(runner.cast(karsus).commit());
    runner.advance_until_stack_empty();
    if let WaitingFor::NamedChoice { options, .. } = &runner.state().waiting_for {
        let protector = options[0].clone();
        choose(&mut runner, &protector);
        runner.advance_until_stack_empty();
    }
    assert!(
        matches!(
            runner.state().waiting_for,
            WaitingFor::Priority { player: P0 }
        ),
        "{:?}",
        runner.state().waiting_for
    );
    assert_eq!(
        runner.state().objects[&theirs].zone,
        Zone::Graveyard,
        "the battle's damage is dealt"
    );
    assert_eq!(
        runner.state().objects[&mine].zone,
        Zone::Battlefield,
        "my creatures have protection from battles"
    );
}

#[test]
fn stenn_makes_kindred_spells_cheaper() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let stenn = scenario
        .add_creature_to_hand_from_oracle(P0, "Stenn, Paranoid Partisan", 2, 2, STENN)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let cost = ManaCost::Cost {
        shards: vec![ManaCostShard::Black],
        generic: 1,
    };
    let inversion = scenario
        .add_spell_to_hand_from_oracle(P0, "Nameless Inversion", true, NAMELESS_INVERSION)
        .with_mana_cost(cost.clone())
        .id();
    let murder = scenario
        .add_spell_to_hand_from_oracle(P0, "Doom Blade", true, "Destroy target nonblack creature.")
        .with_mana_cost(cost.clone())
        .id();
    let mut runner = scenario.build();
    let types = &mut runner
        .state_mut()
        .objects
        .get_mut(&inversion)
        .unwrap()
        .card_types;
    types.core_types.push(CoreType::Kindred);
    assert_eq!(
        offered(&mut runner, stenn),
        [
            "Artifact",
            "Battle",
            "Enchantment",
            "Instant",
            "Kindred",
            "Planeswalker",
            "Sorcery"
        ]
    );
    choose(&mut runner, "Kindred");
    let display = |id| display_spell_cost(runner.state(), P0, id).unwrap();
    assert_eq!(
        display(inversion),
        ManaCost::Cost {
            shards: vec![ManaCostShard::Black],
            generic: 0
        }
    );
    assert_eq!(display(murder), cost, "no kindred spell");
}

/// The opponent's hand is seen before the card type is chosen, and lands are among them.
#[test]
fn arachne_looks_at_a_hand_and_makes_battles_dearer() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let arachne = scenario
        .add_creature_to_hand_from_oracle(P0, "Arachne, Psionic Weaver", 3, 3, ARACHNE)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let karsus = scenario
        .add_siege_to_hand_from_oracle(P1, "Invasion of Karsus", KARSUS)
        .with_mana_cost(ManaCost::generic(4))
        .id();
    let bear = scenario
        .add_creature_to_hand(P1, "Grizzly Bears", 2, 2)
        .with_mana_cost(ManaCost::generic(2))
        .id();
    let mut runner = scenario.build();
    let mut options = offered(&mut runner, arachne);
    if !options.iter().any(|option| option == "Battle") {
        // The opponent whose hand it is.
        let opponent = options[0].clone();
        choose(&mut runner, &opponent);
        let WaitingFor::NamedChoice { options: types, .. } = &runner.state().waiting_for else {
            panic!("no card type: {:?}", runner.state().waiting_for);
        };
        options = types.clone();
    }
    let state = runner.state();
    assert_eq!(state.private_look_player, Some(P0));
    for card in [karsus, bear] {
        assert!(state.private_look_ids.contains(&card));
    }
    assert_eq!(
        options,
        [
            "Artifact",
            "Battle",
            "Enchantment",
            "Instant",
            "Kindred",
            "Land",
            "Planeswalker",
            "Sorcery"
        ]
    );
    choose(&mut runner, "Battle");
    let display = |id| display_spell_cost(runner.state(), P1, id).unwrap();
    assert_eq!(display(karsus), ManaCost::generic(5));
    assert_eq!(display(bear), ManaCost::generic(2), "no battle");
}

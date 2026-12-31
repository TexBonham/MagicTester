//! An outlaw is an Assassin, a Mercenary, a Pirate, a Rogue or a Warlock; no creature has the type
//! "Outlaw". "Non-outlaw" leaves those five out, and mana "only for outlaw spells" pays for them.

use engine::game::casting::can_cast_object_now;
use engine::game::layers::flush_layers;
use engine::game::scenario::{GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::keywords::Keyword;
use engine::types::mana::{ManaColor, ManaCost};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const SHOOT_THE_SHERIFF: &str = "Destroy target non-outlaw creature. (Assassins, Mercenaries, Pirates, Rogues, and Warlocks are outlaws. Everyone else is fair game.)";
const DISCREET_RETREAT: &str = "Enchant land\nEnchanted land has \"{T}: Add two mana of any one color. Spend this mana only to cast outlaw spells or activate abilities of outlaw sources.\" (Assassins, Mercenaries, Pirates, Rogues, and Warlocks are outlaws.)\nWhenever you cast your first outlaw spell each turn, you draw a card and you lose 1 life.";
const CAUGHT_IN_THE_CROSSFIRE: &str = "Spree (Choose one or more additional costs.)\n+ {1} — Caught in the Crossfire deals 2 damage to each outlaw creature. (Assassins, Mercenaries, Pirates, Rogues, and Warlocks are outlaws.)\n+ {1} — Caught in the Crossfire deals 2 damage to each non-outlaw creature.";

#[test]
fn an_outlaw_can_t_be_shot() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let bear = scenario
        .add_creature(P1, "Grizzly Bears", 2, 2)
        .with_subtypes(vec!["Bear"])
        .id();
    let elf = scenario
        .add_creature(P1, "Test Elf", 1, 1)
        .with_subtypes(vec!["Elf", "Druid"])
        .id();
    for outlaw in ["Assassin", "Mercenary", "Pirate", "Rogue", "Warlock"] {
        scenario
            .add_creature(P1, outlaw, 2, 2)
            .with_subtypes(vec!["Human", outlaw]);
    }
    scenario
        .add_creature(P1, "Woodland Changeling", 2, 2)
        .with_subtypes(vec!["Shapeshifter"])
        .with_keyword(Keyword::Changeling);
    let shoot = scenario
        .add_spell_to_hand_from_oracle(P0, "Shoot the Sheriff", true, SHOOT_THE_SHERIFF)
        .id();
    let mut runner = scenario.build();
    // The list of creature types that a changeling has.
    runner.state_mut().all_creature_types = ["Bear", "Elf", "Rogue"].map(String::from).to_vec();
    let card_id = runner.state().objects[&shoot].card_id;
    runner
        .act(GameAction::CastSpell {
            object_id: shoot,
            card_id,
            targets: vec![],
            payment_mode: CastPaymentMode::Auto,
        })
        .unwrap();
    let WaitingFor::TargetSelection { target_slots, .. } = &runner.state().waiting_for else {
        panic!("a target is asked for: {:?}", runner.state().waiting_for);
    };
    assert_eq!(
        target_slots[0].legal_targets,
        [TargetRef::Object(bear), TargetRef::Object(elf)]
    );
}

#[test]
fn the_crossfire_hits_one_side() {
    for (mode, outlaw_lives) in [(0, false), (1, true)] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        let rogue = scenario
            .add_creature(P1, "Prickly Marmoset", 2, 2)
            .with_subtypes(vec!["Rogue"])
            .id();
        let bear = scenario
            .add_creature(P1, "Grizzly Bears", 2, 2)
            .with_subtypes(vec!["Bear"])
            .id();
        scenario.add_basic_land(P0, ManaColor::Red);
        let crossfire = scenario
            .add_spell_to_hand_from_oracle(
                P0,
                "Caught in the Crossfire",
                true,
                CAUGHT_IN_THE_CROSSFIRE,
            )
            .id();
        let mut runner = scenario.build();
        runner.cast(crossfire).modes(&[mode]).resolve();
        runner.advance_until_stack_empty();
        let lives = [rogue, bear].map(|id| runner.state().objects[&id].zone == Zone::Battlefield);
        assert_eq!(lives, [outlaw_lives, !outlaw_lives], "mode {mode}");
    }
}

#[test]
fn mana_for_outlaw_spells_casts_a_pirate() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let land = scenario.add_basic_land(P0, ManaColor::Black);
    let retreat = scenario
        .add_enchantment_from_oracle(P0, "Discreet Retreat", DISCREET_RETREAT)
        .with_subtypes(vec!["Aura"])
        .id();
    let [pirate, bear] = ["Pirate", "Bear"].map(|subtype| {
        scenario
            .add_creature_to_hand(P0, subtype, 2, 2)
            .with_subtypes(vec![subtype])
            .with_mana_cost(ManaCost::generic(2))
            .id()
    });
    scenario.with_library_top(P0, &["Plains"]);
    let mut runner = scenario.build();
    {
        let state = runner.state_mut();
        state
            .objects
            .get_mut(&land)
            .unwrap()
            .attachments
            .push(retreat);
        state.objects.get_mut(&retreat).unwrap().attached_to = Some(land.into());
        flush_layers(state);
    }
    assert!(!can_cast_object_now(runner.state(), P0, bear));
    assert!(can_cast_object_now(runner.state(), P0, pirate));
    runner.cast(pirate).resolve();
    assert_eq!(
        runner.state().objects[&pirate].zone,
        Zone::Battlefield,
        "the two mana of the enchanted land pay for it"
    );
}

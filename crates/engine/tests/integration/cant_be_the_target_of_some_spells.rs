//! "Can't be the target of black or red spells your opponents control", "of abilities from artifact
//! sources", "can't be countered by blue or black spells": a prohibition of the spells and
//! abilities that it names, and of no others.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::{CastPaymentMode, StackEntryKind, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

const PALADIN: &str = "First strike\nLifelink\nThis creature can't be the target of black or red spells your opponents control.";
const REVENGE: &str = "This spell can't be countered.\nHaste\nThis creature can't be the target of nongreen spells or abilities from nongreen sources.";
const SHANNA: &str = "Shanna can't be the target of abilities your opponents control.\nShanna gets +1/+1 for each creature you control.";
const FOLIAGE: &str = "Creatures can't be the targets of spells.";
const TETSUO: &str = "Tetsuo Umezawa can't be the target of Aura spells.\n{U}{B}{B}{R}, {T}: Destroy target tapped or blocking creature.";
const ARTIFACT_WARD: &str = "Enchant creature\nEnchanted creature can't be blocked by artifact creatures.\nPrevent all damage that would be dealt to enchanted creature by artifact sources.\nEnchanted creature can't be the target of abilities from artifact sources.";
const VEIL: &str = "Spells you control can't be countered by blue or black spells this turn, and creatures you control can't be the targets of blue or black spells this turn.";
const DOMINANCE: &str = "Choose one —\n• Destroy target blue or black noncreature permanent.\n• Permanents you control can't be the targets of blue or black spells your opponents control this turn.";
const PINGER: &str = "{T}: This permanent deals 1 damage to any target.";

struct Board {
    scenario: GameScenario,
}

impl Board {
    fn new() -> Self {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        Self { scenario }
    }

    /// A one-mana removal spell of the color in the player's hand.
    fn removal(&mut self, player: PlayerId, color: ManaColor) -> ObjectId {
        self.scenario
            .add_spell_to_hand_from_oracle(player, "Murder", true, "Destroy target creature.")
            .with_mana_cost(ManaCost::generic(0))
            .with_color(vec![color])
            .id()
    }

    fn pinger(&mut self, player: PlayerId, artifact: bool, color: Vec<ManaColor>) -> ObjectId {
        let mut card =
            self.scenario
                .add_creature_from_oracle(player, "Prodigal Pyromancer", 1, 1, PINGER);
        if artifact {
            card.as_artifact_creature();
        }
        card.with_color(color).id()
    }
}

/// Whether its controller, given priority, may choose the creature as the target of the spell in
/// hand or of the permanent's ability.
fn may_target(runner: &GameRunner, source: ObjectId, target: ObjectId) -> bool {
    let mut state = runner.state().clone();
    let object = &state.objects[&source];
    let player = object.controller;
    let action = if object.zone == Zone::Battlefield {
        GameAction::ActivateAbility {
            source_id: source,
            ability_index: 0,
            payment_mode: CastPaymentMode::Auto,
        }
    } else {
        GameAction::CastSpell {
            object_id: source,
            card_id: object.card_id,
            targets: vec![],
            payment_mode: CastPaymentMode::Auto,
        }
    };
    state.priority_player = player;
    state.waiting_for = WaitingFor::Priority { player };
    let mut trial = GameRunner::from_state(state);
    if trial.act(action).is_err() {
        return false;
    }
    match &trial.state().waiting_for {
        WaitingFor::TargetSelection {
            target_slots,
            selection,
            ..
        } => target_slots[selection.current_slot]
            .legal_targets
            .contains(&TargetRef::Object(target)),
        // The only legal target is chosen without a question.
        WaitingFor::Priority { .. } => trial.state().stack.back().is_some_and(|entry| {
            entry
                .ability()
                .is_some_and(|ability| ability.targets == [TargetRef::Object(target)])
        }),
        other => panic!("an unexpected question: {other:?}"),
    }
}

#[test]
fn fiendslayer_paladin_refuses_black_and_red_spells_of_opponents() {
    let mut board = Board::new();
    let paladin = board
        .scenario
        .add_creature_from_oracle(P0, "Fiendslayer Paladin", 2, 2, PALADIN)
        .id();
    let [black, red, white] =
        [ManaColor::Black, ManaColor::Red, ManaColor::White].map(|color| board.removal(P1, color));
    let my_black = board.removal(P0, ManaColor::Black);
    let black_ability = board.pinger(P1, false, vec![ManaColor::Black]);
    let runner = board.scenario.build();
    assert!(!may_target(&runner, black, paladin));
    assert!(!may_target(&runner, red, paladin));
    assert!(may_target(&runner, white, paladin));
    assert!(may_target(&runner, my_black, paladin), "it is mine");
    assert!(may_target(&runner, black_ability, paladin), "no spell");
}

#[test]
fn gaeas_revenge_refuses_everything_that_isnt_green() {
    let mut board = Board::new();
    let revenge = board
        .scenario
        .add_creature_from_oracle(P0, "Gaea's Revenge", 8, 5, REVENGE)
        .id();
    let [black, green] = [ManaColor::Black, ManaColor::Green].map(|color| board.removal(P1, color));
    let my_red = board.removal(P0, ManaColor::Red);
    let colorless_ability = board.pinger(P0, true, vec![]);
    let green_ability = board.pinger(P1, false, vec![ManaColor::Green]);
    let runner = board.scenario.build();
    assert!(!may_target(&runner, black, revenge));
    assert!(may_target(&runner, green, revenge));
    assert!(!may_target(&runner, my_red, revenge), "mine, too");
    assert!(!may_target(&runner, colorless_ability, revenge));
    assert!(may_target(&runner, green_ability, revenge));
}

#[test]
fn spells_alone_and_abilities_alone() {
    let mut board = Board::new();
    let shanna = board
        .scenario
        .add_creature_from_oracle(P0, "Shanna, Sisay's Legacy", 0, 0, SHANNA)
        .id();
    let warded = board.scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let ward = board
        .scenario
        .add_creature(P0, "Artifact Ward", 0, 0)
        .as_enchantment()
        .with_subtypes(vec!["Aura"])
        .from_oracle_text_with_keywords(&["enchant"], ARTIFACT_WARD)
        .id();
    let spell = board.removal(P1, ManaColor::Black);
    let pinger = board.pinger(P1, false, vec![ManaColor::Red]);
    let my_pinger = board.pinger(P0, false, vec![ManaColor::Red]);
    let construct = board.pinger(P1, true, vec![]);
    let mut runner = board.scenario.build();
    runner.attach_as_bestowed_aura(ward, warded);
    assert!(may_target(&runner, spell, shanna));
    assert!(!may_target(&runner, pinger, shanna));
    assert!(may_target(&runner, my_pinger, shanna));
    assert!(may_target(&runner, spell, warded));
    assert!(may_target(&runner, pinger, warded));
    assert!(!may_target(&runner, construct, warded));
}

#[test]
fn dense_foliage_and_tetsuo() {
    let mut board = Board::new();
    let bears = board.scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let foliage = board
        .scenario
        .add_enchantment_from_oracle(P0, "Dense Foliage", FOLIAGE)
        .id();
    let spell = board.removal(P1, ManaColor::Green);
    let pinger = board.pinger(P1, false, vec![ManaColor::Red]);
    let mut runner = board.scenario.build();
    assert!(!may_target(&runner, spell, bears));
    assert!(may_target(&runner, pinger, bears));
    let mut events = Vec::new();
    engine::game::zones::move_to_zone(runner.state_mut(), foliage, Zone::Graveyard, &mut events);
    assert!(may_target(&runner, spell, bears), "the Foliage is gone");

    let mut board = Board::new();
    let tetsuo = board
        .scenario
        .add_creature_from_oracle(P0, "Tetsuo Umezawa", 3, 3, TETSUO)
        .id();
    let spell = board.removal(P1, ManaColor::Black);
    let aura = board
        .scenario
        .add_spell_to_hand(P0, "Holy Strength", false)
        .as_enchantment()
        .with_subtypes(vec!["Aura"])
        .from_oracle_text_with_keywords(
            &["enchant"],
            "Enchant creature\nEnchanted creature gets +1/+2.",
        )
        .id();
    let runner = board.scenario.build();
    assert!(!may_target(&runner, aura, tetsuo));
    assert!(may_target(&runner, spell, tetsuo));
}

/// P0 has resolved `text` (its second mode, if it has two) in their own turn.
fn after(name: &str, text: &str, mut board: Board) -> GameRunner {
    let spell = board
        .scenario
        .add_spell_to_hand_from_oracle(P0, name, true, text)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let mut runner = board.scenario.build();
    let cast = runner.cast(spell);
    if name == "Display of Dominance" {
        cast.modes(&[1]).resolve();
    } else {
        cast.resolve();
    }
    runner
}

#[test]
fn autumns_veil_and_display_of_dominance_hold_for_the_turn() {
    for (name, text, mine_too) in [
        ("Autumn's Veil", VEIL, true),
        ("Display of Dominance", DOMINANCE, false),
    ] {
        let mut board = Board::new();
        let bears = board.scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
        let theirs = board.scenario.add_creature(P1, "Hill Giant", 3, 3).id();
        let [black, white] =
            [ManaColor::Black, ManaColor::White].map(|color| board.removal(P1, color));
        let my_black = board.removal(P0, ManaColor::Black);
        let black_ability = board.pinger(P1, false, vec![ManaColor::Black]);
        let runner = after(name, text, board);
        assert!(!may_target(&runner, black, bears), "{name}");
        assert!(may_target(&runner, white, bears), "{name}");
        assert_eq!(may_target(&runner, my_black, bears), !mine_too, "{name}");
        assert!(may_target(&runner, black_ability, bears), "{name}");
        assert!(may_target(&runner, my_black, theirs), "{name}");
    }
}

/// P0 casts a creature after Autumn's Veil, P1 a counterspell of the color. Whether the creature
/// was countered.
fn is_countered(color: ManaColor) -> bool {
    let mut board = Board::new();
    let giant = board
        .scenario
        .add_creature_to_hand(P0, "Hill Giant", 3, 3)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let counter = board
        .scenario
        .add_spell_to_hand_from_oracle(P1, "Cancel", true, "Counter target spell.")
        .with_mana_cost(ManaCost::generic(0))
        .with_color(vec![color])
        .id();
    let mut runner = after("Autumn's Veil", VEIL, board);
    drop(runner.cast(giant).commit());
    runner.act(GameAction::PassPriority).unwrap();
    assert!(matches!(
        runner.state().waiting_for,
        WaitingFor::Priority { player: P1 }
    ));
    drop(runner.cast(counter).target_object(giant).commit());
    assert!(
        runner
            .state()
            .stack
            .iter()
            .any(|entry| entry.id == counter && matches!(entry.kind, StackEntryKind::Spell { .. })),
        "the spell can still be targeted"
    );
    runner.advance_until_stack_empty();
    assert_eq!(runner.state().objects[&counter].zone, Zone::Graveyard);
    runner.state().objects[&giant].zone == Zone::Graveyard
}

#[test]
fn autumns_veil_stops_a_blue_counterspell_but_no_green_one() {
    assert!(!is_countered(ManaColor::Blue));
    assert!(!is_countered(ManaColor::Black));
    assert!(is_countered(ManaColor::Green));
}

//! Arcane Lighthouse, The Black Gate and Duplicant, each played with its whole text.

use engine::ai_support::legal_actions;
use engine::game::combat::AttackTarget;
use engine::game::scenario::{GameRunner, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::card_type::CoreType;
use engine::types::game_state::WaitingFor;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::KeywordKind;
use engine::types::mana::ManaType::{self, Black, Blue, Colorless, Green, Red, White};
use engine::types::mana::ManaUnit;
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

use crate::support::deck_play::{
    activate, activate_until, cast, mana_pool, pass_until, play_land, power_toughness, reloaded,
    settle, settle_until, tap_for_mana, tapped, zone, Answers, Table,
};

const P2: PlayerId = PlayerId(2);

fn has(runner: &GameRunner, id: ObjectId, kind: KeywordKind) -> bool {
    runner.state().objects[&id].has_keyword_kind(kind)
}

fn hexproof(runner: &GameRunner, id: ObjectId) -> bool {
    has(runner, id, KeywordKind::Hexproof)
}

fn shroud(runner: &GameRunner, id: ObjectId) -> bool {
    has(runner, id, KeywordKind::Shroud)
}

fn life(runner: &GameRunner, player: PlayerId) -> i32 {
    runner.state().players[usize::from(player.0)].life
}

/// The player with priority passes it on, and nothing else happens.
fn pass(runner: &mut GameRunner) {
    runner
        .act(GameAction::PassPriority)
        .expect("priority is passed");
}

/// Goes to the main phase of the next turn.
fn next_turn(runner: &mut GameRunner) {
    let turn = runner.state().turn_number;
    pass_until(runner, Phase::End, &mut Answers::default());
    pass_until(runner, Phase::Upkeep, &mut Answers::default());
    pass_until(runner, Phase::PreCombatMain, &mut Answers::default());
    assert_eq!(runner.state().turn_number, turn + 1);
}

/// Cards to draw, so that nobody loses to an empty library.
fn libraries(table: &mut Table, players: &[PlayerId]) {
    for &player in players {
        table.library(player, &["Plains"; 8]);
    }
}

// Arcane Lighthouse: "{1}, {T}: Until end of turn, creatures your opponents control lose hexproof
// and shroud and can't have hexproof or shroud."

const LIGHTHOUSE: usize = 1;

#[test]
fn arcane_lighthouse_makes_its_own_mana() {
    let mut table = Table::new(2);
    let lighthouse = table.battlefield(P0, "Arcane Lighthouse");
    let mut runner = table.start();
    tap_for_mana(&mut runner, lighthouse, None);
    assert_eq!(mana_pool(&runner, P0), [(Colorless, 1)].into());
}

#[test]
fn a_creature_hit_by_arcane_lighthouse_cant_be_made_hexproof_in_response_to_a_spell() {
    let mut table = Table::new(2);
    let lighthouse = table.battlefield(P0, "Arcane Lighthouse");
    let bolt = table.hand(P0, "Lightning Bolt");
    let bear = table.battlefield(P1, "Grizzly Bears");
    let guile = table.hand(P1, "Ranger's Guile");
    table.mana(P0, &[(Colorless, 1), (Red, 1)]);
    table.mana(P1, &[(Green, 1)]);
    let mut runner = table.start();
    activate(&mut runner, lighthouse, LIGHTHOUSE, &mut Answers::default());

    pass(&mut runner);
    cast(&mut runner, guile, &mut Answers::targeting(&[bear]));
    // The rest of the spell works.
    assert_eq!(power_toughness(&runner, bear), (3, 3));
    assert!(!hexproof(&runner, bear));

    cast(&mut runner, bolt, &mut Answers::targeting(&[bear]));
    assert_eq!(zone(&runner, bear), Zone::Graveyard);
}

/// Equipment, an instant and a creature that comes later, all in the turn of the player who is
/// hit; the game is saved and loaded after the ability has resolved.
#[test]
fn arcane_lighthouse_denies_both_keywords_until_the_turn_ends() {
    let mut table = Table::new(2);
    let lighthouse = table.battlefield(P1, "Arcane Lighthouse");
    let own = table.battlefield(P1, "Slippery Bogle");
    let bear = table.battlefield(P0, "Grizzly Bears");
    let bogle = table.battlefield(P0, "Slippery Bogle");
    let boots = table.battlefield(P0, "Swiftfoot Boots");
    let greaves = table.battlefield(P0, "Lightning Greaves");
    let veil = table.hand(P0, "Snakeskin Veil");
    let later = table.hand(P0, "Slippery Bogle");
    table.mana(P0, &[(Colorless, 1), (Green, 2)]);
    table.mana(P1, &[(Colorless, 1)]);
    libraries(&mut table, &[P0, P1]);
    let mut runner = table.start();
    assert!(hexproof(&runner, bogle));

    pass(&mut runner);
    activate(&mut runner, lighthouse, LIGHTHOUSE, &mut Answers::default());
    let mut runner = reloaded(&runner);
    assert!(!hexproof(&runner, bogle));
    assert!(hexproof(&runner, own), "only opponents' creatures are hit");

    // Later effects of static abilities give what they give besides.
    activate(&mut runner, boots, 0, &mut Answers::targeting(&[bear]));
    activate(&mut runner, greaves, 0, &mut Answers::targeting(&[bear]));
    assert!(has(&runner, bear, KeywordKind::Haste));
    assert_eq!(
        (hexproof(&runner, bear), shroud(&runner, bear)),
        (false, false)
    );
    // So does a spell.
    cast(&mut runner, veil, &mut Answers::targeting(&[bogle]));
    assert_eq!(power_toughness(&runner, bogle), (2, 2));
    assert!(!hexproof(&runner, bogle));
    // "The second ability applies only to creatures controlled by your opponents when it resolves."
    cast(&mut runner, later, &mut Answers::default());
    assert!(hexproof(&runner, later));

    next_turn(&mut runner);
    assert_eq!(
        (hexproof(&runner, bear), shroud(&runner, bear)),
        (true, true)
    );
    assert!(hexproof(&runner, bogle));
}

/// "Can't have" isn't an ability of the creature: it stays when the creature loses all abilities.
#[test]
fn arcane_lighthouse_outlasts_the_loss_of_all_abilities() {
    for frog_first in [true, false] {
        let mut table = Table::new(2);
        let lighthouse = table.battlefield(P0, "Arcane Lighthouse");
        let frog = table.hand(P0, "Turn to Frog");
        let bear = table.battlefield(P1, "Grizzly Bears");
        let guile = table.hand(P1, "Ranger's Guile");
        table.mana(P0, &[(Colorless, 2), (Blue, 1)]);
        table.mana(P1, &[(Green, 1)]);
        let mut runner = table.start();
        if frog_first {
            cast(&mut runner, frog, &mut Answers::targeting(&[bear]));
        }
        activate(&mut runner, lighthouse, LIGHTHOUSE, &mut Answers::default());
        if !frog_first {
            cast(&mut runner, frog, &mut Answers::targeting(&[bear]));
        }
        pass(&mut runner);
        cast(&mut runner, guile, &mut Answers::targeting(&[bear]));
        assert_eq!(power_toughness(&runner, bear), (2, 2));
        assert!(!hexproof(&runner, bear), "Turn to Frog first: {frog_first}");
    }
}

/// "Hexproof from black" is hexproof, too.
#[test]
fn arcane_lighthouse_takes_hexproof_from_a_quality() {
    let mut table = Table::new(2);
    let lighthouse = table.battlefield(P0, "Arcane Lighthouse");
    let murder = table.hand(P0, "Murder");
    let knight = table.battlefield(P1, "Knight of Grace");
    table.mana(P0, &[(Colorless, 2), (Black, 2)]);
    let mut runner = table.start();
    assert!(hexproof(&runner, knight));
    activate(&mut runner, lighthouse, LIGHTHOUSE, &mut Answers::default());
    assert!(!hexproof(&runner, knight));
    cast(&mut runner, murder, &mut Answers::targeting(&[knight]));
    assert_eq!(zone(&runner, knight), Zone::Graveyard);
}

/// "Continuous effects generated by the resolution of spells and abilities that would give hexproof
/// or shroud to one of the affected creatures aren't created": Hisoka's Guard, which stays tapped,
/// gives nothing in the next turn either.
#[test]
fn an_effect_that_starts_under_arcane_lighthouse_doesnt_give_shroud_later() {
    for lighthouse_first in [true, false] {
        let mut table = Table::new(2);
        let lighthouse = table.battlefield(P1, "Arcane Lighthouse");
        let guard = table.battlefield(P0, "Hisoka's Guard");
        let bear = table.battlefield(P0, "Grizzly Bears");
        table.mana(P0, &[(Colorless, 1), (Blue, 1)]);
        table.mana(P1, &[(Colorless, 1)]);
        libraries(&mut table, &[P0, P1]);
        let mut runner = table.start();
        if !lighthouse_first {
            activate(&mut runner, guard, 0, &mut Answers::targeting(&[bear]));
            assert!(shroud(&runner, bear));
        }
        pass(&mut runner);
        activate(&mut runner, lighthouse, LIGHTHOUSE, &mut Answers::default());
        if lighthouse_first {
            activate(&mut runner, guard, 0, &mut Answers::targeting(&[bear]));
        }
        assert!(!shroud(&runner, bear));
        next_turn(&mut runner);
        assert!(tapped(&runner, guard));
        assert_eq!(shroud(&runner, bear), !lighthouse_first);
    }
}

/// The class: an Archetype denies its keyword as long as it is there. A spell that would have given
/// the keyword gave nothing, also once the Archetype is gone.
#[test]
fn an_archetype_stops_a_spell_from_giving_its_keyword_for_good() {
    let mut table = Table::new(2);
    let archetype = table.battlefield(P0, "Archetype of Endurance");
    let bear = table.battlefield(P1, "Grizzly Bears");
    let bogle = table.battlefield(P1, "Slippery Bogle");
    let knight = table.battlefield(P1, "Knight of Grace");
    let guile = table.hand(P1, "Ranger's Guile");
    let murder = table.hand(P0, "Doom Blade");
    let unsummon = table.hand(P0, "Unsummon");
    table.mana(P0, &[(Colorless, 1), (Black, 1), (Blue, 1)]);
    table.mana(P1, &[(Green, 1)]);
    let mut runner = table.start();
    assert!(hexproof(&runner, archetype));
    assert!(!hexproof(&runner, bogle));
    assert!(!hexproof(&runner, knight));
    pass(&mut runner);
    cast(&mut runner, guile, &mut Answers::targeting(&[bear]));
    assert_eq!(power_toughness(&runner, bear), (3, 3));
    assert!(!hexproof(&runner, bear));
    cast(&mut runner, murder, &mut Answers::targeting(&[knight]));
    assert_eq!(zone(&runner, knight), Zone::Graveyard);
    cast(&mut runner, unsummon, &mut Answers::targeting(&[archetype]));
    assert_eq!(zone(&runner, archetype), Zone::Hand);
    assert!(hexproof(&runner, bogle), "its own hexproof is back");
    assert!(!hexproof(&runner, bear), "the spell's part never began");
}

/// "Gain that ability", for an ability that was chosen, gives nothing either, now or later.
/// Another choice shows that the creature is reached.
#[test]
fn an_archetype_stops_a_chosen_keyword_for_good() {
    for (choice, kind, gained) in [
        ("First Strike", KeywordKind::FirstStrike, false),
        ("Vigilance", KeywordKind::Vigilance, true),
    ] {
        let mut table = Table::new(2);
        let archetype = table.battlefield(P0, "Archetype of Courage");
        let unsummon = table.hand(P0, "Unsummon");
        table.battlefield(P1, "Angelic Skirmisher");
        let bear = table.battlefield(P1, "Grizzly Bears");
        let mut runner = table.start();
        let mut answers = Answers::default();
        pass_until(&mut runner, Phase::BeginCombat, &mut answers);
        settle_until(&mut runner, "NamedChoice", &mut answers);
        runner
            .act(GameAction::ChooseOption {
                choice: choice.to_owned(),
            })
            .expect("the ability is chosen");
        settle(&mut runner, &mut answers);
        assert_eq!(has(&runner, bear, kind), gained, "{choice}");

        let blue = ManaUnit::new(Blue, ObjectId(0), false, vec![]);
        runner.state_mut().players[0].mana_pool.add(blue);
        cast(&mut runner, unsummon, &mut Answers::targeting(&[archetype]));
        assert_eq!(zone(&runner, archetype), Zone::Hand);
        assert_eq!(runner.state().phase, Phase::BeginCombat);
        assert_eq!(has(&runner, bear, kind), gained, "{choice}, later");
    }
}

// The Black Gate: "{1}{B}, {T}: Choose a player with the most life or tied for most life. Target
// creature can't be blocked by creatures that player controls this turn."

const GATE: usize = 1;
const GATE_MANA: [(ManaType, usize); 2] = [(Black, 1), (Colorless, 1)];

/// Starts the game, and P0 plays The Black Gate for 3 life; then the players have these totals.
fn start_with_gate(mut table: Table, lives: &[i32]) -> (GameRunner, ObjectId) {
    for (player, &life) in lives.iter().enumerate() {
        let paid = if player == 0 { 3 } else { 0 };
        table
            .scenario
            .with_life(PlayerId(player as u8), life + paid);
    }
    let gate = table.hand(P0, "The Black Gate");
    let mut runner = table.start();
    play_land(&mut runner, gate, &mut Answers::default());
    let totals: Vec<_> = runner.state().players.iter().map(|p| p.life).collect();
    assert_eq!(totals, lives);
    assert!(!tapped(&runner, gate));
    (runner, gate)
}

/// The players that may be chosen, and what a bot in the caster's seat may answer.
fn choosable(runner: &GameRunner) -> (Vec<String>, Vec<String>) {
    let WaitingFor::NamedChoice {
        player, options, ..
    } = &runner.state().waiting_for
    else {
        panic!("a player is chosen: {:?}", runner.state().waiting_for);
    };
    assert_eq!(*player, P0);
    let answers = legal_actions(runner.state())
        .into_iter()
        .filter_map(|action| match action {
            GameAction::ChooseOption { choice } => Some(choice),
            _ => None,
        })
        .collect();
    (options.clone(), answers)
}

/// Whether `blocker` may block `attacker` in the combat of this turn, where `decoy`, which anyone
/// may block, attacks as well.
fn may_block(runner: &GameRunner, attacker: ObjectId, decoy: ObjectId, blocker: ObjectId) -> bool {
    let mut runner = GameRunner::from_state(runner.state().clone());
    let defender = AttackTarget::Player(runner.state().objects[&blocker].controller);
    runner.advance_to_combat();
    runner
        .declare_attackers(&[(attacker, defender), (decoy, defender)])
        .expect("both attack");
    for _ in 0..4 {
        if let WaitingFor::DeclareBlockers {
            valid_block_targets,
            ..
        } = &runner.state().waiting_for
        {
            let blockable = &valid_block_targets[&blocker];
            assert!(blockable.contains(&decoy));
            let may = blockable.contains(&attacker);
            assert_eq!(may, runner.declare_blockers(&[(blocker, attacker)]).is_ok());
            return may;
        }
        pass(&mut runner);
    }
    panic!("nobody declares blockers");
}

#[test]
fn the_black_gate_enters_for_life_or_tapped_and_makes_black_mana() {
    // The first replacement choice pays.
    for (choice, paid) in [(0, 3), (1, 0)] {
        let mut table = Table::new(2);
        let gate = table.hand(P0, "The Black Gate");
        let mut runner = table.start();
        let mut answers = Answers {
            replacement: choice,
            ..Default::default()
        };
        play_land(&mut runner, gate, &mut answers);
        assert_eq!(life(&runner, P0), 20 - paid);
        assert_eq!(tapped(&runner, gate), paid == 0);
        if paid > 0 {
            tap_for_mana(&mut runner, gate, None);
            assert_eq!(mana_pool(&runner, P0), [(Black, 1)].into());
        }
    }
}

/// A land that is on the board when the game starts has declined its payment: The Black Gate and
/// a shock land, for either player.
#[test]
fn a_land_on_the_starting_board_paid_nothing_as_it_entered() {
    for name in ["The Black Gate", "Steam Vents"] {
        let mut table = Table::new(2);
        let lands = [P0, P1].map(|player| table.battlefield(player, name));
        let runner = table.start();
        assert_eq!([P0, P1].map(|player| life(&runner, player)), [20, 20]);
        for land in lands {
            assert_eq!(zone(&runner, land), Zone::Battlefield, "{name}");
            assert!(tapped(&runner, land), "{name}");
        }
        assert_eq!(runner.waiting_for_kind(), "Priority");
    }
}

/// Mox Diamond would be in the graveyard without its payment, so a board can't start with it.
#[test]
#[should_panic(expected = "paused on an unsupported as-enters choice")]
fn a_card_that_needs_its_payment_isnt_put_on_a_starting_board() {
    let mut table = Table::new(2);
    table.hand(P0, "Forest");
    table.battlefield(P0, "Mox Diamond");
}

#[test]
fn the_black_gate_offers_the_players_with_the_most_life() {
    let cases: [(&[i32], &[&str]); 8] = [
        (&[30, 40, 20], &["1"]),
        (&[40, 40, 20], &["0", "1"]),
        (&[20, 40, 40], &["1", "2"]),
        (&[50, 40, 40], &["0"]),
        (&[20, 20, 20], &["0", "1", "2"]),
        // One opponent, and three.
        (&[20, 21], &["1"]),
        (&[21, 20], &["0"]),
        (&[40, 12, 40, 39], &["0", "2"]),
    ];
    for (lives, expected) in cases {
        let mut table = Table::new(lives.len() as u8);
        let bear = table.battlefield(P0, "Grizzly Bears");
        table.mana(P0, &GATE_MANA);
        let (mut runner, gate) = start_with_gate(table, lives);
        let mut answers = Answers::targeting(&[bear]);
        activate_until(&mut runner, gate, GATE, "NamedChoice", &mut answers);
        let (offered, answerable) = choosable(&runner);
        assert_eq!(offered, expected, "{lives:?}");
        assert_eq!(answerable, expected, "{lives:?}");
        // Whichever is chosen, the game goes on.
        for choice in offered {
            let mut runner = GameRunner::from_state(runner.state().clone());
            runner
                .act(GameAction::ChooseOption { choice })
                .expect("the choice is accepted");
            settle(&mut runner, &mut Answers::default());
            assert_eq!(runner.waiting_for_kind(), "Priority");
        }
        let refused = (0..lives.len()).map(|player| player.to_string());
        for choice in refused.filter(|player| !expected.contains(&player.as_str())) {
            let mut runner = GameRunner::from_state(runner.state().clone());
            assert!(runner.act(GameAction::ChooseOption { choice }).is_err());
        }
    }
}

/// P1 and P2 are tied and P1 is chosen; the game is saved and loaded before the choice.
#[test]
fn the_black_gate_stops_the_blocks_of_the_chosen_player_only() {
    let mut table = Table::new(3);
    let bear = table.battlefield(P0, "Grizzly Bears");
    let decoy = table.battlefield(P0, "Grizzly Bears");
    let own = table.battlefield(P0, "Hill Giant");
    let first = table.battlefield(P1, "Hill Giant");
    let second = table.battlefield(P2, "Hill Giant");
    let viper = table.hand(P1, "Ambush Viper");
    let bolt = table.hand(P0, "Lightning Bolt");
    table.mana(P0, &[(Black, 1), (Colorless, 1), (Red, 1)]);
    table.mana(P1, &[(Colorless, 1), (Green, 1)]);
    libraries(&mut table, &[P0, P1, P2]);
    let (mut runner, gate) = start_with_gate(table, &[30, 40, 40]);
    let mut answers = Answers {
        player: Some(P1),
        ..Answers::targeting(&[bear])
    };
    activate_until(&mut runner, gate, GATE, "NamedChoice", &mut answers);
    let mut runner = reloaded(&runner);
    settle(&mut runner, &mut answers);

    // "Any changes in life total won't affect which creatures can block."
    let mut bolted = Answers {
        targets: vec![TargetRef::Player(P1)],
        ..Default::default()
    };
    cast(&mut runner, bolt, &mut bolted);
    assert_eq!(life(&runner, P1), 37);
    // "Including creatures that weren't on the battlefield."
    pass(&mut runner);
    cast(&mut runner, viper, &mut Answers::default());

    assert!(!may_block(&runner, bear, decoy, first));
    assert!(!may_block(&runner, bear, decoy, viper));
    assert!(may_block(&runner, bear, decoy, second));

    // Only this turn: P0's next one.
    for _ in 0..3 {
        next_turn(&mut runner);
    }
    assert_eq!(runner.state().active_player, P0);
    assert!(may_block(&runner, bear, decoy, first));
    assert_eq!(zone(&runner, own), Zone::Battlefield);
}

/// The caster has the most life: their own creatures are the ones that can't block, so both
/// opponents' creatures may.
#[test]
fn the_black_gate_may_only_choose_a_leading_caster() {
    let mut table = Table::new(3);
    let bear = table.battlefield(P0, "Grizzly Bears");
    let decoy = table.battlefield(P0, "Grizzly Bears");
    let blockers = [P1, P2].map(|player| table.battlefield(player, "Hill Giant"));
    table.mana(P0, &GATE_MANA);
    let (mut runner, gate) = start_with_gate(table, &[50, 20, 20]);
    let mut answers = Answers {
        player: Some(P0),
        ..Answers::targeting(&[bear])
    };
    activate(&mut runner, gate, GATE, &mut answers);
    assert_eq!(answers.count("NamedChoice"), 1);
    for blocker in blockers {
        assert!(may_block(&runner, bear, decoy, blocker));
    }
}

/// An opponent's creature is the target, and the caster is the chosen player: the caster's
/// creatures can't block it.
#[test]
fn the_black_gate_can_stop_the_casters_own_blocks() {
    let mut table = Table::new(2);
    let blocker = table.battlefield(P0, "Hill Giant");
    let bear = table.battlefield(P1, "Grizzly Bears");
    let decoy = table.battlefield(P1, "Grizzly Bears");
    libraries(&mut table, &[P0, P1]);
    let (mut runner, gate) = start_with_gate(table, &[50, 20]);
    next_turn(&mut runner);
    assert_eq!(runner.state().active_player, P1);
    pass(&mut runner);
    for kind in [Black, Colorless] {
        let unit = ManaUnit::new(kind, ObjectId(0), false, vec![]);
        runner.state_mut().players[0].mana_pool.add(unit);
    }
    let mut answers = Answers {
        player: Some(P0),
        ..Answers::targeting(&[bear])
    };
    activate(&mut runner, gate, GATE, &mut answers);
    assert!(!may_block(&runner, bear, decoy, blocker));
}

// Duplicant: "Imprint — When this creature enters, you may exile target nontoken creature. As long
// as a card exiled with this creature is a creature card, this creature has the power, toughness,
// and creature types of the last creature card exiled with it. It's still a Shapeshifter."

/// Power, toughness and subtypes in alphabetical order.
fn looks(runner: &GameRunner, id: ObjectId) -> ((i32, i32), Vec<String>) {
    let mut subtypes = runner.state().objects[&id].card_types.subtypes.clone();
    subtypes.sort();
    (power_toughness(runner, id), subtypes)
}

fn as_printed() -> ((i32, i32), Vec<String>) {
    ((2, 4), vec!["Shapeshifter".to_owned()])
}

fn like(power: i32, toughness: i32, types: &[&str]) -> ((i32, i32), Vec<String>) {
    let types = types.iter().map(|&kind| kind.to_owned()).collect();
    ((power, toughness), types)
}

/// "You may": yes, with these targets.
fn exiling(targets: &[ObjectId]) -> Answers {
    Answers {
        accept: true,
        ..Answers::targeting(targets)
    }
}

#[test]
fn duplicant_has_the_power_toughness_and_creature_types_of_the_exiled_creature() {
    let mut table = Table::new(2);
    let duplicant = table.hand(P0, "Duplicant");
    let wurm = table.battlefield(P1, "Craw Wurm");
    let forest = table.battlefield(P1, "Forest");
    let growth = table.hand(P0, "Giant Growth");
    let pull = table.hand(P0, "Pull from Eternity");
    table.mana(P0, &[(Colorless, 6), (Green, 1), (White, 1)]);
    let mut runner = table.start();
    let mut answers = exiling(&[wurm]);
    cast(&mut runner, duplicant, &mut answers);
    assert_eq!(zone(&runner, wurm), Zone::Exile);
    assert!(answers
        .asked
        .iter()
        .all(|asked| !asked.offered.contains(&forest)));
    assert_eq!(
        looks(&runner, duplicant),
        like(6, 4, &["Shapeshifter", "Wurm"])
    );
    let object = &runner.state().objects[&duplicant];
    assert_eq!(
        object.card_types.core_types,
        [CoreType::Artifact, CoreType::Creature]
    );
    assert!(object.color.is_empty(), "only these three");

    let mut runner = reloaded(&runner);
    // It is the base power and toughness: other effects still count.
    cast(&mut runner, growth, &mut Answers::targeting(&[duplicant]));
    assert_eq!(power_toughness(&runner, duplicant), (9, 7));

    // The card leaves exile.
    cast(&mut runner, pull, &mut Answers::targeting(&[wurm]));
    assert_eq!(zone(&runner, wurm), Zone::Graveyard);
    assert_eq!(looks(&runner, duplicant), like(5, 7, &["Shapeshifter"]));
}

#[test]
fn duplicant_that_exiles_nothing_stays_as_printed() {
    let mut table = Table::new(2);
    let duplicant = table.hand(P0, "Duplicant");
    let wurm = table.battlefield(P1, "Craw Wurm");
    table.mana(P0, &[(Colorless, 6)]);
    let mut runner = table.start();
    let mut answers = Answers::targeting(&[wurm]);
    cast(&mut runner, duplicant, &mut answers);
    assert_eq!(answers.count("OptionalEffectChoice"), 1);
    assert_eq!(zone(&runner, wurm), Zone::Battlefield);
    assert_eq!(looks(&runner, duplicant), as_printed());
}

/// Nature's Revolt makes a land a creature on the battlefield. The exiled card is a land card.
#[test]
fn duplicant_ignores_an_exiled_card_that_isnt_a_creature_card() {
    let mut table = Table::new(2);
    let duplicant = table.hand(P0, "Duplicant");
    table.battlefield(P1, "Nature's Revolt");
    let forest = table.battlefield(P1, "Forest");
    table.mana(P0, &[(Colorless, 6)]);
    let mut runner = table.start();
    cast(&mut runner, duplicant, &mut exiling(&[forest]));
    assert_eq!(zone(&runner, forest), Zone::Exile);
    assert_eq!(looks(&runner, duplicant), as_printed());
}

/// "You may exile target nontoken creature": a token is no target.
#[test]
fn duplicant_cant_exile_a_token() {
    let mut table = Table::new(2);
    let duplicant = table.hand(P0, "Duplicant");
    let reinforcements = table.hand(P1, "Resolute Reinforcements");
    table.mana(P0, &[(Colorless, 6)]);
    table.mana(P1, &[(Colorless, 1), (White, 1)]);
    let mut runner = table.start();
    pass(&mut runner);
    cast(&mut runner, reinforcements, &mut Answers::default());
    let state = runner.state();
    let token = *state
        .battlefield
        .iter()
        .find(|id| state.objects[*id].is_token)
        .expect("a Soldier token");
    let mut answers = exiling(&[token, reinforcements]);
    cast(&mut runner, duplicant, &mut answers);
    assert_eq!(zone(&runner, reinforcements), Zone::Exile);
    assert!(answers
        .asked
        .iter()
        .all(|asked| !asked.offered.contains(&token)));
    assert_eq!(
        looks(&runner, duplicant),
        like(1, 1, &["Human", "Shapeshifter", "Soldier"])
    );
}

/// "Abilities that define a * in a creature's power and toughness apply while that card is in
/// exile", and "are constantly updated". Its "you" there is its owner.
#[test]
fn duplicant_follows_the_star_of_the_exiled_card() {
    let mut table = Table::new(2);
    let duplicant = table.hand(P0, "Duplicant");
    let crusader = table.battlefield(P1, "Crusader of Odric");
    for name in ["Grizzly Bears", "Hill Giant", "Craw Wurm"] {
        table.battlefield(P1, name);
    }
    let viper = table.hand(P1, "Ambush Viper");
    table.mana(P0, &[(Colorless, 6)]);
    table.mana(P1, &[(Colorless, 1), (Green, 1)]);
    let mut runner = table.start();
    cast(&mut runner, duplicant, &mut exiling(&[crusader]));
    assert_eq!(zone(&runner, crusader), Zone::Exile);
    let types = ["Human", "Shapeshifter", "Soldier"];
    assert_eq!(looks(&runner, duplicant), like(3, 3, &types));
    pass(&mut runner);
    cast(&mut runner, viper, &mut Answers::default());
    assert_eq!(looks(&runner, duplicant), like(4, 4, &types));
}

/// Dress Down takes the ability away, but its effect has begun with the creature types and goes
/// on: it still looks at the card in exile, and a star there is still counted. The same for a
/// copy of Duplicant.
#[test]
fn duplicant_keeps_its_looks_when_it_loses_its_abilities() {
    let soldier = ["Human", "Shapeshifter", "Soldier"];
    let cases = [
        // As many as P1 has creatures: three, then two.
        (
            "Crusader of Odric",
            like(3, 3, &soldier),
            like(2, 2, &soldier),
        ),
        (
            "Craw Wurm",
            like(6, 4, &["Shapeshifter", "Wurm"]),
            like(6, 4, &["Shapeshifter", "Wurm"]),
        ),
    ];
    for (name, expected, later) in cases {
        for copied in [false, true] {
            let mut table = Table::new(2);
            let duplicant = table.hand(P0, "Duplicant");
            let clone = table.hand(P0, "Clone");
            let dress_down = table.hand(P0, "Dress Down");
            let bolt = table.hand(P0, "Lightning Bolt");
            let exiled = table.battlefield(P1, name);
            let bears = ["Grizzly Bears"; 3].map(|bear| table.battlefield(P1, bear));
            table.mana(P0, &[(Colorless, 10), (Blue, 2), (Red, 1)]);
            libraries(&mut table, &[P0, P1]);
            let mut runner = table.start();
            let looker = if copied {
                // The first one exiles nothing.
                let mut answers = Answers::targeting(&[exiled]);
                cast(&mut runner, duplicant, &mut answers);
                let mut answers = Answers {
                    picks: vec![duplicant],
                    ..exiling(&[exiled])
                };
                cast(&mut runner, clone, &mut answers);
                clone
            } else {
                cast(&mut runner, duplicant, &mut exiling(&[exiled]));
                duplicant
            };
            assert_eq!(zone(&runner, exiled), Zone::Exile);
            assert_eq!(looks(&runner, looker), expected, "{name}, {copied}");

            cast(&mut runner, dress_down, &mut Answers::default());
            assert_eq!(zone(&runner, dress_down), Zone::Battlefield);
            assert_eq!(zone(&runner, looker), Zone::Battlefield, "{name}, {copied}");
            assert_eq!(looks(&runner, looker), expected, "{name}, {copied}");

            cast(&mut runner, bolt, &mut Answers::targeting(&bears[..1]));
            assert_eq!(zone(&runner, bears[0]), Zone::Graveyard);
            assert_eq!(looks(&runner, looker), later, "{name}, {copied}, later");
        }
    }
}

/// Changeling makes the exiled card every creature type.
#[test]
fn duplicant_is_every_creature_type_with_a_changeling() {
    let mut table = Table::new(2);
    let duplicant = table.hand(P0, "Duplicant");
    let changeling = table.battlefield(P1, "Woodland Changeling");
    table.mana(P0, &[(Colorless, 6)]);
    let mut runner = table.start();
    cast(&mut runner, duplicant, &mut exiling(&[changeling]));
    assert_eq!(zone(&runner, changeling), Zone::Exile);
    let subtypes = &runner.state().objects[&duplicant].card_types.subtypes;
    for kind in ["Shapeshifter", "Goblin", "Wurm"] {
        assert!(subtypes.iter().any(|subtype| subtype == kind), "{kind}");
    }
    assert!(!has(&runner, duplicant, KeywordKind::Changeling));
}

/// With Panharmonicon it exiles two: the last one counts, and the other once that one is gone.
#[test]
fn duplicant_has_the_last_of_two_exiled_creature_cards() {
    let mut table = Table::new(2);
    table.battlefield(P0, "Panharmonicon");
    let duplicant = table.hand(P0, "Duplicant");
    let pull = table.hand(P0, "Pull from Eternity");
    let wurm = table.battlefield(P1, "Craw Wurm");
    let bear = table.battlefield(P1, "Grizzly Bears");
    table.mana(P0, &[(Colorless, 6), (White, 1)]);
    let mut runner = table.start();
    cast(&mut runner, duplicant, &mut exiling(&[wurm, bear]));
    assert_eq!([wurm, bear].map(|id| zone(&runner, id)), [Zone::Exile; 2]);
    let last = *runner.state().exile.iter().next_back().expect("two cards");
    let seen = |runner: &GameRunner, id: ObjectId| {
        if id == wurm {
            assert_eq!(
                looks(runner, duplicant),
                like(6, 4, &["Shapeshifter", "Wurm"])
            );
        } else {
            assert_eq!(
                looks(runner, duplicant),
                like(2, 2, &["Bear", "Shapeshifter"])
            );
        }
    };
    seen(&runner, last);
    cast(&mut runner, pull, &mut Answers::targeting(&[last]));
    assert_eq!(zone(&runner, last), Zone::Graveyard);
    seen(&runner, if last == wurm { bear } else { wurm });
}

/// A copy of Duplicant is another object, and so is Duplicant after it left and came back.
#[test]
fn only_the_duplicant_that_exiled_the_card_has_its_looks() {
    let mut table = Table::new(2);
    let duplicant = table.hand(P0, "Duplicant");
    let clone = table.hand(P0, "Clone");
    let cloudshift = table.hand(P0, "Cloudshift");
    let wurm = table.battlefield(P1, "Craw Wurm");
    let giant = table.battlefield(P1, "Hill Giant");
    table.mana(P0, &[(Colorless, 9), (Blue, 1), (White, 1)]);
    let mut runner = table.start();
    cast(&mut runner, duplicant, &mut exiling(&[wurm]));
    assert_eq!(power_toughness(&runner, duplicant), (6, 4));

    // The copy is made, and its own trigger exiles nothing.
    let mut answers = Answers {
        picks: vec![duplicant],
        ..Answers::targeting(&[giant])
    };
    cast(&mut runner, clone, &mut answers);
    assert_eq!(answers.count("OptionalEffectChoice"), 1);
    assert_eq!(runner.state().objects[&clone].name, "Duplicant");
    assert_eq!(looks(&runner, clone), as_printed());
    assert_eq!(power_toughness(&runner, duplicant), (6, 4));

    cast(
        &mut runner,
        cloudshift,
        &mut Answers::targeting(&[duplicant, giant]),
    );
    assert_eq!(zone(&runner, duplicant), Zone::Battlefield);
    assert_eq!(looks(&runner, duplicant), as_printed());
}

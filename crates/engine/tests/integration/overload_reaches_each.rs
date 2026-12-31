//! Overload: with "each" in place of "target", keywords, "becomes ...", counters, copies and
//! discards reach everything that the words describe, and nothing is targeted. A creature with
//! shroud gets it, too.

use engine::game::combat::AttackTarget;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::counter::CounterType;
use engine::types::identifiers::ObjectId;
use engine::types::keywords::Keyword;
use engine::types::mana::ManaCostShard::{Black, Blue, Colorless, Green, Red};
use engine::types::mana::{ManaCost, ManaCostShard, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

use crate::support::deck_play::{cast, power_toughness, Answers};

const ELDRITCH_IMMUNITY: &str = "Target creature you control gains protection from each color until end of turn.\nOverload {4}{C} (You may cast this spell for its overload cost. If you do, change \"target\" in its text to \"each.\")";
const SCALE_UP: &str = "Until end of turn, target creature you control becomes a green Wurm with base power and toughness 6/4.\nOverload {4}{G}{G} (You may cast this spell for its overload cost. If you do, change \"target\" in its text to \"each.\")";
const FANGS_OF_KALONIA: &str = "Put a +1/+1 counter on target creature you control, then double the number of +1/+1 counters on each creature that had a +1/+1 counter put on it this way.\nOverload {4}{G}{G} (You may cast this spell for its overload cost. If you do, change \"target\" in its text to \"each.\")";
const MIND_RAKE: &str = "Target player discards two cards.\nOverload {1}{B} (You may cast this spell for its overload cost. If you do, change \"target\" in its text to \"each.\")";
const CHEMISTERS_TRICK: &str = "Target creature you don't control gets -2/-0 until end of turn and attacks this turn if able.\nOverload {3}{U}{R} (You may cast this spell for its overload cost. If you do, change \"target\" in its text to \"each.\")";
const MARCH_OF_PROGRESS: &str = "Choose target artifact creature you control. For each creature chosen this way, create a token that's a copy of it.\nOverload {6}{U} (You may cast this spell for its overload cost. If you do, change its text by replacing all instances of \"target\" with \"each.\")";
const SPECTACULAR_SHOWDOWN: &str = "Put a double strike counter on target creature, then goad each creature that had a double strike counter put on it this way. (Until your next turn, those creatures attack each combat if able and attack a player other than you if able.)\nOverload {4}{R}{R}{R} (You may cast this spell for its overload cost. If you do, change \"target\" in its text to \"each.\")";

struct Table {
    scenario: GameScenario,
    spell: ObjectId,
    bear: ObjectId,
    /// Mine, and can't be the target of spells or abilities.
    shrouded: ObjectId,
    theirs: ObjectId,
}

fn table(name: &str, text: &str, printed: ManaCostShard) -> Table {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Plains"; 5]);
    }
    let bear = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let shrouded = scenario
        .add_creature(P0, "Simic Sky Swallower", 6, 6)
        .with_keyword(Keyword::Shroud)
        .id();
    let theirs = scenario.add_creature(P1, "Hill Giant", 3, 3).id();
    let spell = scenario
        .add_spell_to_hand(P0, name, false)
        .from_oracle_text_with_keywords(&["Overload"], text)
        .with_mana_cost(ManaCost::Cost {
            shards: vec![printed],
            generic: 0,
        })
        .id();
    let kinds = [
        ManaType::Colorless,
        ManaType::Black,
        ManaType::Blue,
        ManaType::Red,
        ManaType::Green,
    ];
    let pool = kinds
        .iter()
        .flat_map(|kind| vec![ManaUnit::new(*kind, ObjectId(0), false, vec![]); 5])
        .collect();
    scenario.with_mana_pool(P0, pool);
    Table {
        scenario,
        spell,
        bear,
        shrouded,
        theirs,
    }
}

fn cast_overloaded(runner: &mut GameRunner, spell: ObjectId) -> Answers {
    let mut answers = Answers {
        alternative: true,
        ..Answers::default()
    };
    cast(runner, spell, &mut answers);
    assert_eq!(answers.count("AlternativeCastChoice(Overload)"), 1);
    assert_eq!(answers.count("TargetSelection"), 0, "nothing is targeted");
    answers
}

fn colors_protected_from(runner: &GameRunner, id: ObjectId) -> usize {
    runner.state().objects[&id]
        .keywords
        .iter()
        .filter(|keyword| matches!(keyword, Keyword::Protection(_)))
        .count()
}

#[test]
fn eldritch_immunity_protects_each_of_my_creatures() {
    let t = table("Eldritch Immunity", ELDRITCH_IMMUNITY, Colorless);
    let mut runner = t.scenario.build();
    cast_overloaded(&mut runner, t.spell);
    assert_eq!(colors_protected_from(&runner, t.bear), 5);
    assert_eq!(colors_protected_from(&runner, t.shrouded), 5);
    assert_eq!(colors_protected_from(&runner, t.theirs), 0);

    // For {C} it still has one target.
    let t = table("Eldritch Immunity", ELDRITCH_IMMUNITY, Colorless);
    let mut runner = t.scenario.build();
    cast(&mut runner, t.spell, &mut Answers::targeting(&[t.bear]));
    assert_eq!(colors_protected_from(&runner, t.bear), 5);
    assert_eq!(colors_protected_from(&runner, t.shrouded), 0);
}

#[test]
fn scale_up_makes_each_of_my_creatures_a_wurm() {
    let t = table("Scale Up", SCALE_UP, Green);
    let mut runner = t.scenario.build();
    cast_overloaded(&mut runner, t.spell);
    assert_eq!(power_toughness(&runner, t.bear), (6, 4));
    assert_eq!(power_toughness(&runner, t.shrouded), (6, 4));
    assert_eq!(power_toughness(&runner, t.theirs), (3, 3));
}

#[test]
fn fangs_of_kalonia_doubles_only_the_creatures_that_got_a_counter() {
    let mut t = table("Fangs of Kalonia", FANGS_OF_KALONIA, Green);
    t.scenario
        .with_counter(t.bear, CounterType::Plus1Plus1, 1)
        .with_counter(t.theirs, CounterType::Plus1Plus1, 1);
    let mut runner = t.scenario.build();
    cast_overloaded(&mut runner, t.spell);
    assert_eq!(power_toughness(&runner, t.bear), (6, 6), "(1 + 1) doubled");
    assert_eq!(power_toughness(&runner, t.shrouded), (8, 8));
    assert_eq!(power_toughness(&runner, t.theirs), (4, 4));

    let mut t = table("Fangs of Kalonia", FANGS_OF_KALONIA, Green);
    t.scenario
        .with_counter(t.shrouded, CounterType::Plus1Plus1, 1);
    let mut runner = t.scenario.build();
    cast(&mut runner, t.spell, &mut Answers::targeting(&[t.bear]));
    assert_eq!(power_toughness(&runner, t.bear), (4, 4));
    assert_eq!(power_toughness(&runner, t.shrouded), (7, 7), "not aimed at");
}

#[test]
fn mind_rake_makes_each_player_discard() {
    for overloaded in [true, false] {
        let mut t = table("Mind Rake", MIND_RAKE, Black);
        t.scenario
            .with_cards_in_hand(P0, &["Swamp"; 3])
            .with_cards_in_hand(P1, &["Swamp"; 3]);
        let mut runner = t.scenario.build();
        let hands =
            |runner: &GameRunner| [0, 1].map(|seat: usize| runner.state().players[seat].hand.len());
        let mut answers = Answers {
            alternative: overloaded,
            targets: vec![TargetRef::Player(P1)],
            picks: runner
                .state()
                .players
                .iter()
                .flat_map(|player| player.hand.iter().copied())
                .filter(|id| *id != t.spell)
                .collect(),
            ..Answers::default()
        };
        cast(&mut runner, t.spell, &mut answers);
        assert_eq!(hands(&runner), if overloaded { [1, 1] } else { [3, 1] });
        assert_eq!(answers.targets.len(), usize::from(overloaded));
    }
}

#[test]
fn chemisters_trick_makes_each_creature_of_the_opponent_attack() {
    let t = table("Chemister's Trick", CHEMISTERS_TRICK, Blue);
    let mut scenario = t.scenario;
    let goblin = scenario.add_creature(P1, "Raging Goblin", 1, 1).id();
    let mut runner = scenario.build();
    cast_overloaded(&mut runner, t.spell);
    assert_eq!(power_toughness(&runner, t.theirs), (1, 3));
    assert_eq!(power_toughness(&runner, goblin), (-1, 1));
    assert_eq!(power_toughness(&runner, t.bear), (2, 2));
    // My own creatures may stay at home.
    runner.advance_to_combat();
    runner
        .declare_attackers(&[(t.bear, AttackTarget::Player(P1))])
        .expect("the other one doesn't have to");
}

#[test]
fn march_of_progress_copies_each_artifact_creature() {
    let t = table("March of Progress", MARCH_OF_PROGRESS, Blue);
    let mut scenario = t.scenario;
    let mut golem = |player, name: &str| {
        let id = scenario.add_creature(player, name, 3, 3).id();
        id
    };
    let mine = [golem(P0, "Obsianus Golem"), golem(P0, "Stone Golem")];
    let theirs = golem(P1, "Phyrexian Hulk");
    let mut runner = scenario.build();
    for id in [mine[0], mine[1], theirs] {
        let object = runner.state_mut().objects.get_mut(&id).expect("a golem");
        for types in [&mut object.card_types, &mut object.base_card_types] {
            types
                .core_types
                .push(engine::types::card_type::CoreType::Artifact);
        }
    }
    cast_overloaded(&mut runner, t.spell);
    let state = runner.state();
    let mut copies: Vec<&str> = state
        .battlefield
        .iter()
        .filter(|id| state.objects[id].is_token)
        .map(|id| state.objects[id].name.as_str())
        .collect();
    copies.sort_unstable();
    assert_eq!(copies, ["Obsianus Golem", "Stone Golem"]);
}

#[test]
fn spectacular_showdown_goads_the_creature_with_the_new_counter() {
    let t = table("Spectacular Showdown", SPECTACULAR_SHOWDOWN, Red);
    let mut scenario = t.scenario;
    let goblin = scenario.add_creature(P1, "Raging Goblin", 1, 1).id();
    let mut runner = scenario.build();
    cast(&mut runner, t.spell, &mut Answers::targeting(&[t.theirs]));
    let goaded = |runner: &GameRunner, id| !runner.state().objects[&id].goaded_by.is_empty();
    assert!(goaded(&runner, t.theirs));
    assert!(!goaded(&runner, goblin));
    assert!(!goaded(&runner, t.bear));
    assert_eq!(runner.state().objects[&t.spell].zone, Zone::Graveyard);
}

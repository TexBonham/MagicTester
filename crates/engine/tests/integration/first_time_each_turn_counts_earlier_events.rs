//! CR 603.2: "for the first time each turn" is part of the event. What happened before the
//! permanent entered was the first time, so the next one triggers nothing (ruling of Whispering
//! Snitch: "If you surveil before Whispering Snitch enters the battlefield, surveilling again
//! during that turn won't cause its ability to trigger.").

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;

/// A permanent that watches, and an instruction that does what it watches for.
struct Pair {
    watcher: (&'static str, &'static str),
    spell: (&'static str, &'static str),
    target: bool,
    library: usize,
}

const DANNY_PINK: Pair = Pair {
    watcher: (
        "Danny Pink",
        "Mentor (Whenever this creature attacks, put a +1/+1 counter on target attacking creature with lesser power.)\nCreatures you control have \"Whenever one or more counters are put on this creature for the first time each turn, draw a card.\"",
    ),
    spell: ("Battlegrowth", "Put a +1/+1 counter on target creature."),
    target: true,
    library: 12,
};
const RIELLE: Pair = Pair {
    watcher: (
        "Rielle, the Everwise",
        "Rielle gets +1/+0 for each instant and sorcery card in your graveyard.\nWhenever you discard one or more cards for the first time each turn, draw that many cards.",
    ),
    spell: (
        "Burning Inquiry",
        "Each player draws three cards, then discards three cards at random.",
    ),
    target: false,
    library: 12,
};
/// With an empty library there is nothing to choose; it is a surveil all the same.
const WHISPERING_SNITCH: Pair = Pair {
    watcher: (
        "Whispering Snitch",
        "Whenever you surveil for the first time each turn, this creature deals 1 damage to each opponent and you gain 1 life.",
    ),
    spell: ("Contingency Plan", "Surveil 5."),
    target: false,
    library: 0,
};
const ERDWAL_ILLUMINATOR: Pair = Pair {
    watcher: (
        "Erdwal Illuminator",
        "Flying\nWhenever you investigate for the first time each turn, investigate an additional time.",
    ),
    spell: (
        "Confront the Unknown",
        "Investigate, then target creature gets +1/+1 until end of turn for each Clue you control.",
    ),
    target: true,
    library: 12,
};
const AKIM: Pair = Pair {
    watcher: (
        "Akim, the Soaring Wind",
        "Flying\nWhenever you create one or more tokens for the first time each turn, create a 1/1 white Bird creature token with flying.\n{3}{U}{R}{W}: Creature tokens you control gain double strike until end of turn.",
    ),
    spell: (
        "Raise the Alarm",
        "Create two 1/1 white Soldier creature tokens.",
    ),
    target: false,
    library: 12,
};

/// The spell resolves, and what it set off; returns how many abilities triggered at first.
fn cast(runner: &mut GameRunner, card: ObjectId, target: Option<ObjectId>) -> usize {
    let cast = runner.cast(card);
    match target {
        Some(target) => cast.target_object(target).commit(),
        None => cast.commit(),
    };
    runner.pass_both_players();
    let triggered = runner.state().stack.len();
    runner.advance_until_stack_empty();
    triggered
}

/// P0 casts the spell twice; the watcher enters before the first one or between the two. How
/// often each of them set it off.
fn triggers(pair: &Pair, watcher_first: bool) -> [usize; 2] {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    scenario.with_library_top(P0, &vec!["Library Card"; pair.library]);
    scenario.with_library_top(P1, &["Library Card"; 12]);
    let bears = scenario.add_creature(P0, "Grizzly Bears", 2, 2).id();
    let (name, text) = pair.watcher;
    let watcher = scenario
        .add_creature_to_hand_from_oracle(P0, name, 2, 2, text)
        .with_mana_cost(ManaCost::generic(0))
        .id();
    let (name, text) = pair.spell;
    let spells = [(); 2].map(|()| {
        scenario
            .add_spell_to_hand_from_oracle(P0, name, false, text)
            .with_mana_cost(ManaCost::generic(0))
            .id()
    });
    let target = pair.target.then_some(bears);
    let mut runner = scenario.build();
    if watcher_first {
        cast(&mut runner, watcher, None);
    }
    let first = cast(&mut runner, spells[0], target);
    if !watcher_first {
        cast(&mut runner, watcher, None);
    }
    [first, cast(&mut runner, spells[1], target)]
}

#[test]
fn an_event_before_the_permanent_entered_was_the_first() {
    for pair in [&DANNY_PINK, &WHISPERING_SNITCH, &ERDWAL_ILLUMINATOR, &AKIM] {
        assert_eq!(triggers(pair, true), [1, 0], "{}", pair.watcher.0);
        assert_eq!(triggers(pair, false), [0, 0], "{}", pair.watcher.0);
    }
}

/// Burning Inquiry would discard the cards the test still needs, so the earlier discard is only
/// put on record.
#[test]
fn rielle_draws_for_the_first_discard_only() {
    for (earlier, drawn) in [(false, 3), (true, 0)] {
        let mut scenario = GameScenario::new();
        scenario.at_phase(Phase::PreCombatMain);
        for player in [P0, P1] {
            scenario.with_library_top(player, &["Library Card"; 12]);
        }
        let (name, text) = RIELLE.watcher;
        scenario.add_creature_from_oracle(P0, name, 0, 3, text);
        let (name, text) = RIELLE.spell;
        let inquiry = scenario
            .add_spell_to_hand_from_oracle(P0, name, false, text)
            .with_mana_cost(ManaCost::generic(0))
            .id();
        let mut runner = scenario.build();
        if earlier {
            // P0 discarded a card before Rielle entered.
            engine::game::restrictions::record_discard(runner.state_mut(), P0);
        }
        cast(&mut runner, inquiry, None);
        assert_eq!(runner.state().players[0].hand.len(), drawn);
    }
}

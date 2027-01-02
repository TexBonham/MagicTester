//! CR 701.6a: "Whenever a spell or ability you control counters a spell" is about spells. Baral,
//! Chief of Compliance and Lullmage Mentor get nothing for a countered ability.

use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::ManaCost;
use engine::types::phase::Phase;

const BARAL: &str = "Instant and sorcery spells you cast cost {1} less to cast.\nWhenever a spell or ability you control counters a spell, you may draw a card. If you do, discard a card.";
const LULLMAGE_MENTOR: &str = "Whenever a spell or ability you control counters a spell, you may create a 1/1 blue Merfolk creature token.\nTap seven untapped Merfolk you control: Counter target spell.";
const DISALLOW: &str = "Counter target spell, activated ability, or triggered ability. (Mana abilities can't be targeted.)";
const GLEN_ELENDRAS_ANSWER: &str = "This spell can't be countered.\nCounter all spells your opponents control and all abilities your opponents control. Create a 1/1 blue and black Faerie creature token with flying for each spell and ability countered this way.";
const PINGER: &str = "{T}: This creature deals 1 damage to any target.";
const SHOCK: &str = "Shock deals 2 damage to any target.";

struct Board {
    runner: GameRunner,
    pinger: ObjectId,
    shocks: Vec<ObjectId>,
    counter: ObjectId,
}

/// P0 has a pinger and two Shocks, P1 the watcher and one counterspell.
fn board(watcher: (&str, &str), counter: (&str, &str)) -> Board {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    for player in [P0, P1] {
        scenario.with_library_top(player, &["Library Card"; 6]);
    }
    scenario.add_creature_from_oracle(P1, watcher.0, 1, 3, watcher.1);
    let pinger = scenario
        .add_creature_from_oracle(P0, "Prodigal Pyromancer", 1, 1, PINGER)
        .id();
    let mut spell = |player, name, text| {
        scenario
            .add_spell_to_hand_from_oracle(player, name, true, text)
            .with_mana_cost(ManaCost::generic(0))
            .id()
    };
    let shocks = vec![spell(P0, "Shock", SHOCK), spell(P0, "Shock", SHOCK)];
    let counter = spell(P1, counter.0, counter.1);
    Board {
        runner: scenario.build(),
        pinger,
        shocks,
        counter,
    }
}

impl Board {
    fn ping(&mut self) {
        self.runner
            .act(GameAction::ActivateAbility {
                source_id: self.pinger,
                ability_index: 0,
                payment_mode: CastPaymentMode::Auto,
            })
            .expect("P0 activates");
        self.runner
            .act(GameAction::ChooseTarget {
                target: Some(TargetRef::Player(P1)),
            })
            .expect("any target");
    }

    fn shock(&mut self, at: usize) {
        self.runner.cast(self.shocks[at]).target_player(P1).commit();
    }

    /// P1 counters: how often the watcher asks, with yes for an answer.
    fn counter(&mut self, target: Option<ObjectId>) -> usize {
        self.runner
            .act(GameAction::PassPriority)
            .expect("P0 waits for P1");
        let cast = self.runner.cast(self.counter);
        match target {
            Some(entry) => cast.target_object(entry).commit(),
            None => cast.commit(),
        };
        let mut asked = 0;
        for _ in 0..60 {
            let action = match &self.runner.state().waiting_for {
                WaitingFor::Priority { .. } if self.runner.state().stack.is_empty() => {
                    return asked;
                }
                WaitingFor::Priority { .. } => GameAction::PassPriority,
                WaitingFor::OptionalEffectChoice { player: P1, .. } => {
                    asked += 1;
                    GameAction::DecideOptionalEffect { accept: true }
                }
                WaitingFor::DiscardChoice { cards, count, .. } => GameAction::SelectCards {
                    cards: cards.iter().take(*count).copied().collect(),
                },
                WaitingFor::OrderTriggers { triggers, .. } => GameAction::OrderTriggers {
                    order: (0..triggers.len()).collect(),
                },
                other => panic!("unexpected question: {other:?}"),
            };
            self.runner.act(action).expect("the stack resolves");
        }
        panic!("the stack never settled");
    }

    fn top_of_the_stack(&self) -> ObjectId {
        self.runner.state().stack.back().expect("an entry").id
    }
}

#[test]
fn baral_loots_for_a_countered_spell_only() {
    let mut spell = board(
        ("Baral, Chief of Compliance", BARAL),
        ("Disallow", DISALLOW),
    );
    spell.shock(0);
    let entry = spell.top_of_the_stack();
    assert_eq!(spell.counter(Some(entry)), 1);

    let mut ability = board(
        ("Baral, Chief of Compliance", BARAL),
        ("Disallow", DISALLOW),
    );
    ability.ping();
    let entry = ability.top_of_the_stack();
    assert_eq!(ability.counter(Some(entry)), 0);
    assert_eq!(ability.runner.life(P1), 20, "the ability was countered");
}

/// Two spells and an ability are countered at once: two Merfolk, but three Faeries.
#[test]
fn lullmage_mentor_counts_the_spells_among_what_is_countered() {
    let mut board = board(
        ("Lullmage Mentor", LULLMAGE_MENTOR),
        ("Glen Elendra's Answer", GLEN_ELENDRAS_ANSWER),
    );
    board.ping();
    board.shock(0);
    board.shock(1);
    assert_eq!(board.counter(None), 2);
    assert_eq!(board.runner.life(P1), 20);
    let names = board.runner.battlefield_names();
    let tokens = ["Merfolk", "Faerie"].map(|token| {
        let named = names.iter().filter(|name| *name == token);
        named.count()
    });
    assert_eq!(tokens, [2, 3]);
}

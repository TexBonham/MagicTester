//! A first draft of a plan, made from what the cards of a deck do.
//!
//! It is a draft for the player to correct, so it only proposes what is plain from the
//! cards themselves: what wins the game, what is only worth its mana in the turn that it
//! wins, what grows more dangerous each turn, and what pays more the earlier it is there.
//! It reads the parsed effects and never a name.

use engine::game::DeckEntry;
use engine::types::ability::{
    AbilityCondition, AbilityDefinition, AbilityKind, Comparator, ContinuousModification,
    ControllerRef, Duration, Effect, FilterProp, ManaModification, ObjectScope, PtValue,
    QuantityExpr, QuantityModification, QuantityRef, ReplacementDefinition, SharedQuality,
    StaticCondition, StaticDefinition, TargetFilter, TriggerCondition, TriggerDefinition,
    TypeFilter,
};
use engine::types::card::CardFace;
use engine::types::counter::{CounterMatch, CounterType};
use engine::types::mana::{ManaCost, ManaCostShard};
use engine::types::replacements::ReplacementEvent;
use engine::types::triggers::TriggerMode;
use engine::types::zones::Zone;

use super::{GamePlan, PlanRule, Until, Wanted};
use crate::cast_facts::collect_definitions;
use crate::features::aristocrats::type_filter_names_creatures;
use crate::features::landfall::has_extra_land_drop_static;
use crate::policies::effect_classify::{effect_polarity, EffectPolarity};

/// More early cards than these would only say "play your cards".
const MOST_EARLY_CARDS: usize = 5;

/// A card that costs more life each turn is worth it for a long time; then it isn't.
const LIFE_TO_STOP_AT: u32 = 10;

/// A smaller bonus for the team is no reason to keep a card.
const LEAST_TEAM_BONUS: i32 = 2;

/// Proposes a plan for a deck. `deck` is the main deck; whether the commanders are in it as
/// well makes no difference. The order of the lists doesn't matter either.
pub fn suggest(commanders: &[DeckEntry], deck: &[DeckEntry]) -> GamePlan {
    let commanders = by_cost(commanders);
    let mut cards = by_cost(deck);
    cards.retain(|card| !commanders.iter().any(|other| other.name == card.name));
    cards.extend(&commanders);
    cards.sort_by_key(|card| cost_and_name(card));

    let saved: Vec<PlanRule> = cards.iter().filter_map(|card| saves(card)).collect();
    let is_saved = |card: &CardFace| {
        saved.iter().any(
            |rule| matches!(rule, PlanRule::SaveUntil { card: name, .. } if *name == card.name),
        )
    };
    let mut early: Vec<&CardFace> = commanders
        .iter()
        .copied()
        // For no mana at all it would come with X = 0.
        .filter(|card| !is_saved(card) && !has_x(&card.mana_cost))
        .collect();
    let room = MOST_EARLY_CARDS.saturating_sub(early.len());
    early.extend(
        cards
            .iter()
            .copied()
            .filter(|card| !commanders.iter().any(|other| other.name == card.name))
            .filter(|card| !is_saved(card) && pays_over_time(card))
            .take(room),
    );
    early.sort_by_key(|card| cost_and_name(card));

    // The saved cards stand first: when the moment of one has come it gets the mana, and
    // until then it costs the others nothing.
    let mut rules = saved;
    let wanted: Vec<Wanted> = cards
        .iter()
        .filter(|card| wins_the_game(card))
        .flat_map(|card| {
            let itself = Wanted::Card {
                name: card.name.clone(),
            };
            std::iter::once(itself).chain(
                types_it_counts(card)
                    .into_iter()
                    .map(|subtype| Wanted::NewOfType { subtype }),
            )
        })
        .collect();
    if !wanted.is_empty() {
        rules.push(PlanRule::FindFirst { wanted });
    }
    rules.extend(cards.iter().filter_map(|card| stops_at_life(card)));
    rules.extend(cards.iter().filter_map(|card| ability_that_wins(card)));
    rules.extend(early.into_iter().map(|card| PlanRule::PlayEarly {
        card: card.name.clone(),
    }));
    GamePlan { rules }
}

/// Each card once, the cheapest first.
fn by_cost(entries: &[DeckEntry]) -> Vec<&CardFace> {
    let mut cards: Vec<&CardFace> = entries.iter().map(|entry| &entry.card).collect();
    cards.sort_by_key(|card| cost_and_name(card));
    cards.dedup_by_key(|card| &card.name);
    cards
}

fn cost_and_name(card: &CardFace) -> (u32, &str) {
    (card.mana_cost.mana_value(), &card.name)
}

fn has_x(cost: &ManaCost) -> bool {
    matches!(cost, ManaCost::Cost { shards, .. } if shards.contains(&ManaCostShard::X))
}

/// Every instruction of an ability and of what follows from it.
fn effects(ability: &AbilityDefinition) -> impl Iterator<Item = &Effect> {
    collect_definitions(ability)
        .into_iter()
        .map(|definition| &*definition.effect)
}

/// What a card does as it is cast or enters: its own instructions and its "when this enters".
fn on_arrival(card: &CardFace) -> Vec<&AbilityDefinition> {
    card.abilities
        .iter()
        .filter(|ability| ability.kind == AbilityKind::Spell)
        .chain(
            card.triggers
                .iter()
                .filter(|trigger| {
                    trigger.mode == TriggerMode::ChangesZone
                        && trigger.destination == Some(Zone::Battlefield)
                        && trigger.valid_card == Some(TargetFilter::SelfRef)
                })
                .filter_map(|trigger| trigger.execute.as_deref()),
        )
        .collect()
}

fn activated(card: &CardFace) -> impl Iterator<Item = &AbilityDefinition> {
    card.abilities
        .iter()
        .filter(|ability| ability.kind == AbilityKind::Activated)
}

fn triggered(card: &CardFace) -> impl Iterator<Item = (&TriggerDefinition, &AbilityDefinition)> {
    card.triggers
        .iter()
        .filter_map(|trigger| Some((trigger, trigger.execute.as_deref()?)))
}

// What wins the game.

fn is_a_win(effect: &Effect) -> bool {
    match effect {
        Effect::WinTheGame { target } => {
            matches!(target, None | Some(TargetFilter::Controller))
        }
        Effect::LoseTheGame { target } => match target {
            Some(TargetFilter::Player | TargetFilter::Opponent) => true,
            Some(TargetFilter::Typed(typed)) => typed.controller == Some(ControllerRef::Opponent),
            _ => false,
        },
        _ => false,
    }
}

fn wins(ability: &AbilityDefinition) -> bool {
    effects(ability).any(is_a_win)
}

fn wins_the_game(card: &CardFace) -> bool {
    card.abilities.iter().any(wins) || triggered(card).any(|(_, ability)| wins(ability))
}

/// The types of which the card counts different names before it wins.
fn types_it_counts(card: &CardFace) -> Vec<String> {
    let mut types = Vec::new();
    let mut note = |quantity: &QuantityExpr| {
        let QuantityExpr::Ref {
            qty: QuantityRef::ObjectCountDistinct { filter, qualities },
        } = quantity
        else {
            return;
        };
        let TargetFilter::Typed(typed) = filter else {
            return;
        };
        if !qualities.contains(&SharedQuality::Name) {
            return;
        }
        for of_type in &typed.type_filters {
            if let TypeFilter::Subtype(subtype) = of_type {
                if !types.contains(subtype) {
                    types.push(subtype.clone());
                }
            }
        }
    };
    for ability in card
        .abilities
        .iter()
        .chain(triggered(card).map(|(_, ability)| ability))
        .filter(|ability| wins(ability))
    {
        for definition in collect_definitions(ability) {
            for condition in definition.condition.iter().flat_map(ability_conditions) {
                if let AbilityCondition::QuantityCheck { lhs, .. } = condition {
                    note(lhs);
                }
            }
        }
    }
    for (trigger, ability) in triggered(card) {
        if wins(ability) {
            for condition in trigger.condition.iter().flat_map(trigger_conditions) {
                if let TriggerCondition::QuantityComparison { lhs, .. } = condition {
                    note(lhs);
                }
            }
        }
    }
    types
}

fn ability_conditions(condition: &AbilityCondition) -> Vec<&AbilityCondition> {
    match condition {
        AbilityCondition::And { conditions } | AbilityCondition::Or { conditions } => {
            conditions.iter().flat_map(ability_conditions).collect()
        }
        condition => vec![condition],
    }
}

fn trigger_conditions(condition: &TriggerCondition) -> Vec<&TriggerCondition> {
    match condition {
        TriggerCondition::And { conditions } | TriggerCondition::Or { conditions } => {
            conditions.iter().flat_map(trigger_conditions).collect()
        }
        condition => vec![condition],
    }
}

/// The counters on itself that a card counts before it wins.
fn counters_it_waits_for(card: &CardFace) -> Vec<&CounterType> {
    triggered(card)
        .filter(|(_, ability)| wins(ability))
        .filter_map(|(trigger, _)| trigger.condition.as_ref())
        .flat_map(trigger_conditions)
        .filter_map(|condition| match condition {
            TriggerCondition::HasCounters {
                counters: CounterMatch::OfType(counter),
                ..
            } => Some(counter),
            _ => None,
        })
        .collect()
}

/// The ability that wins, or that brings the counters with which the card wins. With X in
/// its cost it takes all the mana there is, so it gets what is left; otherwise it is paid
/// for each turn.
fn ability_that_wins(card: &CardFace) -> Option<PlanRule> {
    let counters = counters_it_waits_for(card);
    let ability = activated(card).find(|ability| {
        wins(ability) || effects(ability).any(|effect| {
            matches!(effect, Effect::PutCounter { counter_type, target: TargetFilter::SelfRef, .. }
                    if counters.contains(&counter_type))
        })
    })?;
    let card = card.name.clone();
    let is_paid_with_x = ability
        .cost
        .as_ref()
        .and_then(engine::game::extract_x_mana_cost)
        .is_some();
    Some(if is_paid_with_x {
        PlanRule::SpareMana { card }
    } else {
        PlanRule::UseEveryTurn { card }
    })
}

// What is kept for its moment.

fn saves(card: &CardFace) -> Option<PlanRule> {
    let until = if let Some(x) = number_that_gives_more(card) {
        Until::XIsAtLeast { x }
    } else if wins_on_arrival(card) || makes_the_team_bigger(card) {
        Until::ItWins
    } else {
        return None;
    };
    Some(PlanRule::SaveUntil {
        card: card.name.clone(),
        until,
    })
}

/// It wins as it is cast or enters, and does nothing instead when it doesn't.
fn wins_on_arrival(card: &CardFace) -> bool {
    on_arrival(card).into_iter().any(|ability| {
        collect_definitions(ability)
            .into_iter()
            .any(|definition| is_a_win(&definition.effect) && definition.else_ability.is_none())
    })
}

/// All own creatures get more power until the end of the turn. A card with modes has other
/// uses.
fn makes_the_team_bigger(card: &CardFace) -> bool {
    card.modal.is_none()
        && on_arrival(card)
            .into_iter()
            .flat_map(effects)
            .any(|effect| match effect {
                Effect::PumpAll { power, target, .. } => {
                    is_the_own_team(target)
                        && match power {
                            PtValue::Fixed(power) => *power >= LEAST_TEAM_BONUS,
                            PtValue::Variable(_) | PtValue::Quantity(_) => true,
                        }
                }
                Effect::GenericEffect {
                    static_abilities,
                    duration: Some(Duration::UntilEndOfTurn),
                    target: None,
                    ..
                } => static_abilities.iter().any(gives_the_team_power),
                _ => false,
            })
}

fn gives_the_team_power(given: &StaticDefinition) -> bool {
    given.condition.is_none()
        && given.affected.as_ref().is_some_and(is_the_own_team)
        && given
            .modifications
            .iter()
            .any(|modification| match modification {
                ContinuousModification::AddPower { value } => *value >= LEAST_TEAM_BONUS,
                ContinuousModification::AddDynamicPower { .. } => true,
                _ => false,
            })
}

fn is_the_own_team(filter: &TargetFilter) -> bool {
    matches!(filter, TargetFilter::Typed(typed)
        if typed.controller == Some(ControllerRef::You)
            && typed.type_filters.iter().any(type_filter_names_creatures)
            && typed.properties.iter().all(|property| matches!(property, FilterProp::Another)))
}

/// The X from which on a spell does something more, if that is good for its caster.
fn number_that_gives_more(card: &CardFace) -> Option<u32> {
    if !has_x(&card.mana_cost) {
        return None;
    }
    on_arrival(card)
        .into_iter()
        .flat_map(collect_definitions)
        .filter(|definition| effect_polarity(&definition.effect) != EffectPolarity::Harmful)
        .flat_map(|definition| {
            let of_the_step = definition
                .condition
                .iter()
                .flat_map(ability_conditions)
                .filter_map(|condition| match condition {
                    AbilityCondition::QuantityCheck {
                        lhs,
                        comparator,
                        rhs,
                    } => least_x(lhs, comparator, rhs),
                    _ => None,
                });
            let given: &[StaticDefinition] = match &*definition.effect {
                Effect::GenericEffect {
                    static_abilities, ..
                } => static_abilities,
                _ => &[],
            };
            let of_what_it_gives = given.iter().filter_map(|given| match &given.condition {
                Some(StaticCondition::QuantityComparison {
                    lhs,
                    comparator,
                    rhs,
                }) => least_x(lhs, comparator, rhs),
                _ => None,
            });
            of_the_step.chain(of_what_it_gives).collect::<Vec<_>>()
        })
        .min()
}

fn least_x(lhs: &QuantityExpr, comparator: &Comparator, rhs: &QuantityExpr) -> Option<u32> {
    let is_x = match lhs {
        QuantityExpr::Ref {
            qty: QuantityRef::CostXPaid,
        } => true,
        QuantityExpr::Ref {
            qty: QuantityRef::Variable { name },
        } => name == "X",
        _ => false,
    };
    let QuantityExpr::Fixed { value } = rhs else {
        return None;
    };
    let least = match comparator {
        Comparator::GE => *value,
        Comparator::GT => value.checked_add(1)?,
        _ => return None,
    };
    // "If X is 1 or more" only says that there is an X.
    (is_x && least >= 2)
        .then(|| u32::try_from(least).ok())
        .flatten()
}

// What costs more life each turn.

/// The card takes life for each counter on it, in every turn, and its own ability puts them
/// there.
fn stops_at_life(card: &CardFace) -> Option<PlanRule> {
    let takes_life_for = |counter: &CounterType| {
        triggered(card)
            .filter(|(trigger, _)| trigger.mode == TriggerMode::Phase)
            .flat_map(|(_, ability)| effects(ability))
            .any(|effect| {
                matches!(effect, Effect::LoseLife {
                    amount: QuantityExpr::Ref {
                        qty: QuantityRef::CountersOn {
                            scope: ObjectScope::Source,
                            counter_type: Some(of),
                        },
                    },
                    target: None | Some(TargetFilter::Controller),
                } if of == counter)
            })
    };
    activated(card)
        .flat_map(effects)
        .any(|effect| {
            matches!(effect, Effect::PutCounter { counter_type, target: TargetFilter::SelfRef, .. }
                if takes_life_for(counter_type))
        })
        .then(|| PlanRule::StopAtLife {
            card: card.name.clone(),
            life: LIFE_TO_STOP_AT,
        })
}

// What pays more the earlier it is there.

fn pays_over_time(card: &CardFace) -> bool {
    has_extra_land_drop_static(card)
        || card.replacements.iter().any(doubles_mana_or_tokens)
        || triggered(card).any(|(trigger, ability)| adds_mana_to_each_tap(trigger, ability))
}

fn doubles_mana_or_tokens(replacement: &ReplacementDefinition) -> bool {
    let is_own = |owner: &Option<ControllerRef>| matches!(owner, None | Some(ControllerRef::You));
    match replacement.event {
        ReplacementEvent::ProduceMana => matches!(
            replacement.mana_modification,
            Some(ManaModification::Multiply { factor }) if factor >= 2
        ),
        ReplacementEvent::CreateToken => {
            is_own(&replacement.token_owner_scope)
                && matches!(
                    replacement.quantity_modification,
                    Some(QuantityModification::Times { factor }) if factor >= 2
                )
        }
        _ => false,
    }
}

/// "Whenever you tap a land for mana, add one mana", for all lands or all of a type. What
/// is attached to a single land isn't meant.
fn adds_mana_to_each_tap(trigger: &TriggerDefinition, ability: &AbilityDefinition) -> bool {
    let of_all = match &trigger.valid_card {
        Some(TargetFilter::Typed(typed)) => {
            typed.properties.is_empty()
                && matches!(typed.controller, None | Some(ControllerRef::You))
        }
        None => true,
        Some(_) => false,
    };
    matches!(
        trigger.mode,
        TriggerMode::TapsForMana | TriggerMode::ManaAbilityProduced
    ) && of_all
        && effects(ability).any(|effect| matches!(effect, Effect::Mana { .. }))
}

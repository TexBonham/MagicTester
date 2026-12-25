import type {
  DungeonPreview,
  GameAction,
  GameObject,
  GameState,
  ObjectAction,
  ObjectId,
  PendingCast,
  RoomPreview,
  TargetRef,
  WaitingFor,
} from "../../adapter/types.ts";
import type { GameStore } from "../../stores/gameStore.ts";
import type { UiStore } from "../../stores/uiStore.ts";
import { buildGameObject, buildObjectMap } from "../factories/gameObjectFactory.ts";
import {
  buildGameState,
  buildLoopShortcutWaitingFor,
  buildPendingCast,
  buildPlayers,
  buildRespondToShortcutWaitingFor,
  buildStackEntry,
  buildTargetSelectionProgress,
  buildTargetSelectionSlot,
  manaSourceOptionFactory,
} from "../factories/gameStateFactory.ts";

/** One state of the game in which a prompt asks seat 0 something. */
export interface DialogPrompt {
  /** The component that draws it, and which of its cases this is. */
  name: string;
  waitingFor: WaitingFor;
  state?: Partial<GameState>;
  legalActions?: GameAction[];
  legalActionsByObject?: GameStore["legalActionsByObject"];
  /** Prompts that a click opens, not the engine. */
  ui?: Partial<UiStore>;
  /** The name of the button that answers it. */
  main: RegExp;
}

type Data<Type extends WaitingFor["type"]> = Extract<WaitingFor, { type: Type }> extends { data: infer D } ? D : never;

/** The prompt of a type, asked of seat 0. */
function ask<Type extends WaitingFor["type"]>(type: Type, data: Omit<Data<Type>, "player">): WaitingFor {
  return { type, data: { player: 0, ...data } } as unknown as WaitingFor;
}

const green = (generic: number, ...shards: string[]) => ({ type: "Cost" as const, shards: shards as never[], generic });

function card(id: ObjectId, name: string, types: string[], extra: Partial<GameObject> = {}): GameObject {
  return buildGameObject({
    id, card_id: id, name, card_types: { supertypes: [], core_types: types, subtypes: [] },
    mana_cost: types.includes("Land") ? { type: "NoCost" } : green(2, "Green"), ...extra,
  });
}
const creature = (id: ObjectId, name: string, power: number, extra: Partial<GameObject> = {}) =>
  card(id, name, ["Creature"], { power, toughness: power, ...extra });

const LIBRARY_NAMES = [
  "Forest", "Craterhoof Behemoth", "Avenger of Zendikar", "Beast Within", "Heroic Intervention", "Sylvan Library",
  "Reliquary Tower", "Nykthos, Shrine to Nyx", "Oracle of Mul Daya", "Eternal Witness", "Llanowar Elves", "Cultivate",
];
/** Sixty cards of a library. */
export const LIBRARY = Array.from({ length: 60 }, (_, index) => {
  const name = LIBRARY_NAMES[index % LIBRARY_NAMES.length];
  const types = name === "Forest" || name.startsWith("Reliquary") || name.startsWith("Nykthos") ? ["Land"]
    : index % LIBRARY_NAMES.length < 3 || index % LIBRARY_NAMES.length > 7 ? ["Creature"] : ["Instant"];
  return card(100 + index, name, types, { zone: "Library" });
});
const libraryIds = LIBRARY.map(({ id }) => id);
const looked = libraryIds.slice(0, 4);

const OBJECTS = buildObjectMap(
  creature(10, "Omnath, Locus of Mana", 12, {
    is_commander: true, abilities: [{ description: "{T}: Add {G}." }, { description: "Put a +1/+1 counter on target creature." }] as never,
  }),
  creature(11, "Rampaging Baloths", 6),
  creature(12, "Tireless Tracker", 5, { counters: { P1P1: 2 } }),
  creature(20, "Serra Angel", 4, { controller: 1, owner: 1 }),
  creature(21, "Baneslayer Angel", 5, { controller: 1, owner: 1 }),
  card(22, "Invasion of Ikoria", ["Battle"], { controller: 0, defense: 6 } as Partial<GameObject>),
  card(30, "Forest", ["Land"]),
  card(31, "Treasure", ["Artifact"]),
  card(40, "Genesis Wave", ["Sorcery"], { zone: "Stack", mana_cost: green(0, "X", "Green", "Green", "Green") }),
  card(41, "Swords to Plowshares", ["Instant"], { zone: "Stack", controller: 1, owner: 1 }),
  ...[[50, "Heroic Intervention"], [51, "Beast Within"], [52, "Craterhoof Behemoth"], [53, "Forest"], [54, "Cultivate"], [55, "Eternal Witness"]]
    .map(([id, name]) => card(id as number, name as string, ["Instant"], { zone: "Hand" })),
  ...[60, 61, 62].map((id) => card(id, `Buried card ${id}`, ["Creature"], { zone: "Graveyard" })),
  ...LIBRARY,
);
const hand = [50, 51, 52, 53, 54, 55];
const obj = (Object: ObjectId): TargetRef => ({ Object });
const pending = (extra: Partial<PendingCast> = {}) => buildPendingCast({ object_id: 40, card_id: 40, cost: green(0, "X", "Green", "Green", "Green"), ...extra });
const mana = (cost: ReturnType<typeof green>) => ({ type: "Mana", cost });
const life = (amount: number) => ({ type: "PayLife", amount });
const ABILITIES = [0, 1].map((ability_index) => ({ type: "ActivateAbility" as const, data: { source_id: 10, ability_index } })) as ObjectAction[];
const LONG_MODES = [
  "Return target nonland permanent an opponent controls to its owner's hand, then that player discards a card at random.",
  "Creatures you control get +2/+2 and gain trample and hexproof until end of turn. You may sacrifice a creature. When you do, draw cards equal to its power.",
  "Exile up to two target cards from graveyards. For each creature card exiled this way, create a 4/4 green Beast creature token.",
  "You gain life equal to the greatest power among creatures you control.",
];
const modal = (extra: Partial<Data<"ModeChoice">["modal"]> = {}) => ({
  min_choices: 1, max_choices: 2, mode_count: LONG_MODES.length, mode_descriptions: LONG_MODES, allow_repeat_modes: false, ...extra,
});
const rooms = [
  { index: 1, name: "Goblin Lair", text: "Create a 1/1 red Goblin creature token." },
  { index: 2, name: "Mine Tunnels", text: "Create a Treasure token." },
] satisfies RoomPreview[];
const dungeon: DungeonPreview = {
  dungeon: "LostMineOfPhandelver", name: "Lost Mine of Phandelver", room_count: 3,
  entry_room: { index: 0, name: "Cave Entrance", text: "Scry 1." },
  card: { oracle_id: "a", scryfall_id: "b", face_name: "Lost Mine of Phandelver" },
  rooms: [
    { index: 0, name: "Cave Entrance", text: "Scry 1.", next_rooms: [1, 2], marker: { x_permille: 500, y_permille: 215 } },
    { ...rooms[0], next_rooms: [], marker: { x_permille: 310, y_permille: 390 } },
    { ...rooms[1], next_rooms: [], marker: { x_permille: 690, y_permille: 390 } },
  ],
};
const effectZone: Data<"EffectZoneChoice"> = {
  player: 0, cards: hand, count: 1, source_id: 10, effect_kind: "PutOnTopOrBottom", zone: "Hand", destination: "Battlefield",
};

/** The game that every prompt is asked in; a prompt's own `state` goes over it. */
export function dialogPromptState({ waitingFor, state }: Pick<DialogPrompt, "waitingFor" | "state">): GameState {
  return buildGameState({
    players: buildPlayers([
      { id: 0, life: 38, hand, graveyard: [60, 61, 62], library: libraryIds },
      { id: 1, life: 40 }, { id: 2, life: 31 }, { id: 3, life: 40 },
    ]),
    seat_order: [0, 1, 2, 3],
    active_player: 0,
    priority_player: 0,
    turn_number: 9,
    phase: "PreCombatMain",
    objects: OBJECTS,
    battlefield: [10, 11, 12, 20, 21, 22, 30, 31],
    stack: [
      buildStackEntry({ id: 40, source_id: 40, controller: 0, kind: { type: "Spell", data: { card_id: 40 } } }),
      buildStackEntry({ id: 41, source_id: 41, controller: 1, kind: { type: "Spell", data: { card_id: 41 } } }),
    ],
    waiting_for: waitingFor,
    ...state,
  });
}

/** Every prompt that `DialogHost` holds, one or more states for each component. */
export const DIALOG_PROMPTS: DialogPrompt[] = [
  // ── Prompts with a frame of their own ──
  {
    name: "TargetingOverlay",
    waitingFor: ask("TargetSelection", {
      pending_cast: pending({ ability: { targets: [], description: "Exile target creature. Its controller gains life equal to its power." } }),
      target_slots: [buildTargetSelectionSlot({ legal_targets: [obj(10), { Player: 1 }, { Player: 2 }] })],
      selection: buildTargetSelectionProgress({ current_legal_targets: [obj(10), { Player: 1 }, { Player: 2 }] }),
    }),
    state: { derived: { current_target_kind: { type: "ObjectsAndPlayers", data: { category: "Creature" } } } },
    legalActions: [{ type: "CancelCast" }],
    main: /^Choose: Opponent 1$/,
  },
  {
    name: "TargetingOverlay, several picks",
    waitingFor: ask("PayCost", {
      kind: { type: "Sacrifice" }, choices: [10, 11, 12], count: 2, min_count: 2, resume: { type: "Spell", Spell: pending() },
    }),
    main: /^Sacrifice \(0\/2\)$/,
  },
  {
    name: "ManaPaymentUI",
    waitingFor: ask("ManaPayment", {}),
    state: { pending_cast: pending({ cost: green(4, "Green", "Green") }), pending_payment_remaining: green(4, "Green", "Green") } as Partial<GameState>,
    main: /^Pay$/,
  },
  {
    name: "ManaPaymentUI, convoke",
    waitingFor: ask("ManaPayment", { convoke_mode: "Convoke" }),
    state: { pending_cast: pending({ cost: green(4, "Green", "GreenWhite" as string) }) },
    main: /^Pay$/,
  },
  {
    name: "ManaPaymentUI, convoke, creatures tapped",
    waitingFor: ask("ManaPayment", { convoke_mode: "Convoke" }),
    state: {
      pending_cast: pending({ cost: green(4, "Green", "GreenWhite" as string) }),
      players: buildPlayers([
        {
          id: 0, life: 38, hand, graveyard: [60, 61, 62], library: libraryIds,
          mana_pool: { mana: [10, 11].map((source_id) => ({ color: "Green", source_id, restrictions: ["ConvokePayment"] })) } as never,
        },
        { id: 1, life: 40 }, { id: 2, life: 31 }, { id: 3, life: 40 },
      ]),
    },
    main: /^Pay$/,
  },
  { name: "ManaPaymentUI, a mana ability", waitingFor: ask("ManaAbilityManaPayment", { pending_mana_ability: {} }), state: { allows_cancel_cast: true }, main: /^Cancel$/ },
  {
    name: "ManaPaymentUI, Phyrexian mana",
    waitingFor: ask("PhyrexianPayment", { spell_object: 40, shards: [{ shard_index: 0, color: "Green", options: { type: "ManaOrLife" } }] }),
    state: { pending_cast: pending({ cost: green(1, "PhyrexianGreen") }) },
    main: /^Pay$/,
  },
  {
    name: "ManaSourceSelectionUI",
    waitingFor: ask("ManaSourceSelection", { options: [manaSourceOptionFactory.forSource(31).deferred().build(), manaSourceOptionFactory.forSource(30).concrete("Green").build()] }),
    main: /^Treasure/,
  },
  { name: "ChooseXValueUI", waitingFor: ask("ChooseXValue", { min: 0, max: 11, pending_cast: pending() }), main: /^Confirm X = / },
  {
    name: "PayAmountChoiceUI",
    waitingFor: ask("PayAmountChoice", { resource: { type: "Energy" }, min: 0, max: 5, source_id: 10 }),
    main: /^Pay \d+/,
  },
  { name: "AssistPaymentUI", waitingFor: { type: "AssistPayment", data: { caster: 1, chosen: 0, max_generic: 4 } }, main: /^Pay nothing$|^Decline/ },
  {
    name: "UnlessPaymentPanel",
    waitingFor: ask("UnlessPayment", {
      cost: { type: "Fixed", cost: green(3) }, pending_effect: {}, effect_description: "counter Genesis Wave", affected_object: 40,
    }),
    main: /^Pay/,
  },
  {
    name: "SayPhrasePanel",
    waitingFor: ask("UnlessPayment", { cost: { type: "SayPhrase", phrase: "Toy Boat", repetitions: 3 }, pending_effect: {}, effect_description: "sacrifice Toy Boat" }),
    main: /Toy Boat/,
  },
  { name: "CommanderZoneChoiceModal", waitingFor: ask("CommanderZoneChoice", { commander_id: 10, current_zone: "graveyard" }), main: /command zone/i },

  // ── Lists of options (ChoiceModal) ──
  { name: "AssistChoosePlayerModal", waitingFor: ask("AssistChoosePlayer", { candidates: [1, 2, 3], max_generic: 4 }), main: /Opponent 1/ },
  { name: "ClashOpponentModal", waitingFor: ask("ClashChooseOpponent", { candidates: [1, 2], ability: {} }), main: /Opponent 1/ },
  { name: "ZoneOpponentChooserModal", waitingFor: ask("ChooseFromZoneOpponentChooser", { candidates: [1, 2], ability: {} }), main: /Opponent 1/ },
  { name: "PileOpponentModal", waitingFor: ask("SeparatePilesChooseOpponent", { candidates: [1, 2], source_id: 10 }), main: /Opponent 1/ },
  { name: "AnnouncingOpponentModal", waitingFor: ask("ChooseAnnouncingOpponent", { candidates: [1, 2], choice_index: 0, choice_count: 1, pending_cast: {} }), main: /Opponent 1/ },
  { name: "GiftRecipientModal", waitingFor: ask("ChooseGiftRecipient", { candidates: [1, 2], pending_cast: {} }), main: /Opponent 1/ },
  { name: "DrawStepOrderModal", waitingFor: ask("ChooseDrawStepOrder", { candidates: [0, 1] }), main: /Opponent 1/ },
  { name: "EntryControllerModal", waitingFor: ask("EntryControllerChoice", { candidates: [0, 1] }), main: /Opponent 1/ },
  { name: "ResolutionOptionalPaymentModal", waitingFor: ask("ResolutionOptionalPaymentChoice", { source_id: 10, costs: [{ index: 0, cost: mana(green(2)) }, { index: 1, cost: life(3) }] }), main: /pay/i },
  { name: "TopOrBottomModal", waitingFor: ask("TopOrBottomChoice", { object_id: 100 }), main: /top/i },
  { name: "MutateMergeModal", waitingFor: ask("MutateMergeChoice", { merging_id: 52, target_id: 11 }), main: /top|over/i },
  { name: "CipherEncodeModal", waitingFor: ask("CipherEncodeChoice", { card_id: 40, creatures: [10, 11] }), main: /Omnath/ },
  { name: "SpliceOfferModal", waitingFor: ask("SpliceOffer", { pending_cast: pending(), eligible: [50, 51] }), main: /Heroic Intervention/ },
  { name: "MeldChoiceModal", waitingFor: ask("MeldAttackTargetChoice", { context: { source_id: 10, partner_id: 11, controller: 0, expected_source: "Omnath", expected_partner: "Baloths", result: "Brisela", entry: {} as never }, valid_targets: [{ type: "Player", data: 1 }, { type: "Player", data: 2 }] }), main: /^Opponent 1$/ },
  { name: "DefilerPaymentModal", waitingFor: ask("DefilerPayment", { life_cost: 2, mana_reduction: green(0, "Green"), pending_cast: pending() }), main: /pay/i },
  { name: "UnlessPaymentChooseCostModal", waitingFor: ask("UnlessPaymentChooseCost", { costs: [{ type: "PayLife", amount: 3 }, { type: "DiscardCard" }], pending_effect: {}, effect_description: "sacrifice a creature" }), main: /life/i },
  { name: "ActivationCostOneOfChoiceModal", waitingFor: ask("ActivationCostOneOfChoice", { costs: [mana(green(2)), life(2)], pending_cast: pending() }), main: /life|pay/i },
  {
    name: "AbilityChoiceModal",
    waitingFor: ask("Priority", {}),
    ui: { pendingAbilityChoice: { objectId: 10, actions: ABILITIES } },
    legalActionsByObject: { 10: ABILITIES },
    main: /counter on target creature/,
  },
  { name: "OptionalCostModal", waitingFor: ask("OptionalCostChoice", { cost: { type: "Optional", data: { cost: mana(green(4)) } }, times_kicked: 0, pending_cast: pending() }), main: /pay|\{4\}/i },
  { name: "OptionalEffectModal", waitingFor: ask("OptionalEffectChoice", { source_id: 12, description: "You may draw a card. If you do, put two +1/+1 counters on ~, then investigate." }), main: /yes|accept/i },
  { name: "OptionalEffectModal, an opponent may", waitingFor: ask("OpponentMayChoice", { source_id: 20, description: "You may sacrifice a creature.", remaining: [] }), main: /yes|accept/i },
  { name: "TributeModal", waitingFor: ask("TributeChoice", { source_id: 20, count: 3 }), main: /./ },
  { name: "SpellbookDraftModal", waitingFor: ask("SpellbookDraft", { source_id: 10, options: ["Forest", "Craterhoof Behemoth", "Cultivate"], destination: "Hand" }), main: /Craterhoof/ },
  { name: "ExertChoiceModal", waitingFor: ask("ExertChoice", { attacker: 10, permission: {} as never }), main: /exert/i },
  { name: "EnlistChoiceModal", waitingFor: ask("EnlistChoice", { attacker: 10, eligible: [11, 12] }), main: /Baloths/ },

  // ── Windows of their own (DialogShell) ──
  { name: "AdventureCastModal", waitingFor: ask("CastOffer", { kind: { type: "Adventure", object_id: 52, card_id: 52 } }), legalActions: [true, false].map((creature) => ({ type: "ChooseAdventureFace", data: { creature } })) as never, main: /cast|creature/i },
  {
    name: "AlternativeCostModal",
    waitingFor: ask("AlternativeCastChoice", {
      object_id: 52, card_id: 52, keyword: { type: "Evoke" }, normal_cost: green(5, "Green"), alternative_cost: green(1, "Green"),
      alternative_additional_cost: null, alternative_additional_cost_description: null,
    }),
    main: /evoke/i,
  },
  { name: "CascadeChoiceModal", waitingFor: ask("CastOffer", { kind: { type: "Cascade", hit_card: 101, exiled_misses: [100, 102], source_mv: 6 } }), main: /cast/i },
  {
    name: "CastingVariantModal",
    waitingFor: ask("CastingVariantChoice", { object_id: 60, card_id: 60, options: [
      { variant: { type: "Flashback" }, face: "Current", mana_cost: green(2, "Green") },
      { variant: { type: "Escape" }, face: "Current", mana_cost: green(3, "Green") },
    ] }),
    legalActions: [0, 1].map((index) => ({ type: "ChooseCastingVariant", data: { index } })) as never,
    main: /flashback/i,
  },
  { name: "ChooseOneOfBranchModal", waitingFor: ask("ChooseOneOfBranch", { controller: 0, source_id: 10, branches: [{}, {}], branch_descriptions: [LONG_MODES[0], LONG_MODES[1]] }), main: /Return target nonland/ },
  { name: "CombatTaxModal", waitingFor: ask("CombatTaxPayment", { context: { type: "Attacking" }, total_cost: green(4), per_creature: [[10, green(2)], [11, green(2)]], pending: { type: "Attack", data: { attacks: [] } } }), main: /pay/i },
  { name: "FreeCastWindowModal", waitingFor: ask("CastOffer", { kind: { type: "FreeCastWindow", candidates: [100, 101, 103], remaining_casts: 2, face_policy: {} as never, zones: ["Exile"] } }), main: /Craterhoof/ },
  { name: "LifeRedistributionModal", waitingFor: ask("RedistributeLifeTotals", { options: [{ assignment: [[0, 40], [1, 38]] }, { assignment: [[0, 38], [1, 40]] }] }), main: /./ },
  { name: "MiracleRevealModal", waitingFor: ask("CastOffer", { kind: { type: "Miracle", object_id: 50, cost: green(1, "Green") } }), main: /cast/i },
  {
    name: "ModalFaceModal", waitingFor: ask("ModalFaceChoice", { object_id: 52, card_id: 52 }),
    legalActions: [{ type: "ChooseModalFace", data: { back_face: false } }, { type: "ChooseModalFace", data: { back_face: true } }] as never,
    main: /./,
  },
  { name: "PermanentTypeSlotModal", waitingFor: ask("ChoosePermanentTypeSlot", { object_id: 60, card_id: 60, source: 10, available_slots: ["Creature", "Artifact"] }), main: /creature/i },
  { name: "PrecastCopyShortcutOfferModal", waitingFor: { type: "PrecastCopyShortcutOffer", data: { proposer: 0, epoch: 1, route_count: 2 } }, main: /./ },
  { name: "RespondToPrecastCopyShortcutModal", waitingFor: ask("RespondToPrecastCopyShortcut", { epoch: 1 }), main: /accept/i },
  { name: "ResolveAllConsentModal", waitingFor: { type: "ResolveAllConsent", data: { epoch: 1, representative: 0 } }, legalActions: ["Grant", "Decline"].map((type) => ({ type: "RespondResolveAllConsent", data: { epoch: 1, decision: { type } } })) as never, main: /./ },
  { name: "RippleRevealChoiceModal", waitingFor: ask("RippleRevealChoice", { source_id: 10, count: 4 }), main: /reveal/i },
  { name: "ModeChoiceModal", waitingFor: ask("ModeChoice", { modal: modal(), pending_cast: pending() }), main: /confirm|cast/i },
  { name: "ModeChoiceModal, one of several", waitingFor: ask("AbilityModeChoice", { modal: modal({ max_choices: 1 }), source_id: 10, mode_abilities: [], is_activated: false } as never), main: /./ },
  { name: "DeclareShortcutModal", waitingFor: buildLoopShortcutWaitingFor(), main: /./ },
  { name: "RespondToShortcutModal", waitingFor: buildRespondToShortcutWaitingFor(), main: /./ },
  {
    name: "TriggerOrderModal",
    waitingFor: ask("OrderTriggers", { triggers: [
      { source_id: 12, source_name: "Tireless Tracker", description: "Investigate." },
      { source_id: 11, source_name: "Rampaging Baloths", description: "Create a 4/4 green Beast creature token." },
      { source_id: 12, source_name: "Tireless Tracker", description: "Whenever you sacrifice a Clue, put a +1/+1 counter on ~." },
    ] }),
    main: /confirm/i,
  },
  {
    name: "CostReductionOrderModal",
    waitingFor: ask("OrderCostReductions", {
      reductions: [
        { amount: green(1), multiplier: 1, provenance: { type: "Affinity" }, display_name: "Affinity" },
        { amount: green(2), multiplier: 1, provenance: { type: "Undaunted" }, display_name: "Undaunted" },
      ],
      outcomes: [{ order: [0, 1], locked_cost: green(3) }, { order: [1, 0], locked_cost: green(4) }], pending_cast: pending(),
    }),
    main: /confirm|pay/i,
  },
  {
    name: "ReplacementModal",
    waitingFor: ask("ReplacementChoice", { candidate_count: 2, candidates: [
      { source_id: 11, source_name: "Doubling Season", description: "Twice that many counters are put instead." },
      { source_id: 12, source_name: "Hardened Scales", description: "That many plus one counters are put instead." },
    ] }),
    main: /./,
  },
  { name: "PlayerEnchantmentsDialog", waitingFor: ask("Priority", {}), ui: { enchantmentsDialogPlayer: 1 }, state: { objects: { ...OBJECTS, 80: card(80, "Curse of Opulence", ["Enchantment"], { attached_to: { type: "Player", data: 1 } }) }, battlefield: [80], derived: { auras_attached_to_player: { 1: [80] } } }, main: /close/i },
  { name: "SchemesDialog", waitingFor: ask("Priority", {}), ui: { schemesDialogOpen: true }, state: { objects: { ...OBJECTS, 81: card(81, "All in Good Time", ["Scheme"], { zone: "Command", face_down: false }) }, command_zone: [81], derived: { archenemy: { active_scheme_ids: [81], scheme_history: [], scheme_deck_count: 19 } as never } }, main: /close/i },

  // ── Card choices (ChoiceOverlay) ──
  { name: "BattleProtectorModal", waitingFor: ask("BattleProtectorChoice", { battle_id: 22, candidates: [1, 2] }), main: /Opponent 1/ },
  { name: "ReplacementDecisionOrderModal", waitingFor: ask("ReplacementDecisionOrder", { objects: [10, 11] }), main: /Omnath/ },
  { name: "SearchModal", waitingFor: ask("SearchChoice", { cards: libraryIds, count: 1, reveal: true }), main: /confirm/i },
  { name: "SearchPartitionModal", waitingFor: ask("SearchPartitionChoice", { cards: looked, primary_destination: "Battlefield", primary_count: 1, primary_enter_tapped: true, rest_destination: "Hand", source_id: 40 }), main: /confirm/i },
  { name: "LibraryTopArrangementModal", waitingFor: { type: "LibraryTopArrangement", data: { chooser: 0, sets: [{ holder: 0, cards: looked }] } }, main: /confirm/i },
  { name: "ScryModal", waitingFor: ask("ScryChoice", { cards: looked }), main: /confirm/i },
  { name: "SurveilModal", waitingFor: ask("SurveilChoice", { cards: looked }), main: /confirm/i },
  { name: "ArrangePlanarDeckTopModal", waitingFor: ask("ArrangePlanarDeckTopChoice", { cards: looked, keep_on_top: 1 }), main: /confirm/i },
  { name: "RippleBottomOrderModal", waitingFor: ask("RippleBottomOrder", { source_id: 10, cards: looked }), main: /confirm/i },
  { name: "RevealUntilBottomOrderModal", waitingFor: ask("RevealUntilBottomOrder", { source_id: 10, cards: looked }), main: /confirm/i },
  { name: "RevealUntilBottomOrderModal, dig", waitingFor: ask("DigBottomOrder", { source_id: 10, cards: looked }), main: /confirm/i },
  { name: "CoinFlipKeepModal", waitingFor: ask("CoinFlipKeepChoice", { results: [true, false], keep_count: 1 }), main: /^Heads/ },
  { name: "DieKeepModal", waitingFor: ask("DieKeepChoice", { results: [4, 17], ignorable_indices: [0, 1], ignore_count: 1 }), main: /confirm|ignore/i },
  { name: "DigModal", waitingFor: ask("DigChoice", { mode: "Select", cards: looked, keep_count: 1, kept_destination: "Hand", rest_destination: "Library" }), main: /confirm/i },
  { name: "DigRestSplitModal", waitingFor: ask("DigRestSplitChoice", { library_owner: 0, cards: looked, top_count: 2, bottom_count: 2, scope: "partition_and_order" }), main: /confirm/i },
  { name: "RevealModal", waitingFor: ask("RevealChoice", { cards: looked, filter: {} }), main: /confirm/i },
  { name: "OutsideGameModal", waitingFor: ask("OutsideGameChoice", { source_id: 10, choices: [{ source: { type: "FaceUpExile", data: { object_id: 62 } }, count: 1, name: "Buried card 62" }], count: 1, destination: "Hand" }), main: /confirm/i },
  { name: "BoosterPackModal", waitingFor: ask("OutsideGameChoice", { source_id: 10, choices: LIBRARY_NAMES.map((name, pack_slot) => ({ source: { type: "BoosterPack" as const, data: { pack_slot, origin: { type: "Cube" as const }, card: { name } as never } }, count: 1, name })), count: 1, destination: "Hand" }), main: /confirm/i },
  { name: "ChooseFromZoneModal", waitingFor: ask("ChooseFromZoneChoice", { cards: [60, 61, 62], count: 2, source_id: 10 }), main: /confirm/i },
  { name: "BeholdChoiceModal", waitingFor: ask("BeholdChoice", { choices: [10, 11, 52] }), main: /Omnath/ },
  { name: "EmpowerJaceChoiceModal", waitingFor: ask("EmpowerJaceChoice", { source_id: 10, choices: [10, 11], count: 1 }), main: /Omnath/ },
  { name: "MemberOrderChoiceModal", waitingFor: ask("MemberOrderChoice", { source_id: 10, choices: [10, 11], purpose: "InstructionLoop" }), main: /./ },
  { name: "EffectZoneModal", waitingFor: { type: "EffectZoneChoice", data: effectZone }, main: /^Put \(0\/1\)$/ },
  { name: "DrawnThisTurnTopdeckModal", waitingFor: ask("DrawnThisTurnTopdeckChoice", { cards: hand, count: 2, min_count: 2, life_payment: 4, source_id: 10 }), main: /./ },
  { name: "NamedChoiceModal", waitingFor: ask("NamedChoice", { choice_type: "CreatureType", options: ["Beast", "Elf", "Elemental", "Human"], source_id: 10 } as never), main: /./ },
  { name: "SecretAgendaModal", waitingFor: ask("SecretAgendaChoice", { object_id: 10, name_count: 1 }), main: /./ },
  { name: "DamageSourceModal", waitingFor: ask("DamageSourceChoice", { source_filter: {} as never, options: [20, 21] }), main: /./ },
  { name: "VoteChoiceModal", waitingFor: ask("VoteChoice", { remaining_votes: 1, options: ["death", "torture"], option_labels: ["Death", "Torture"], remaining_voters: [[1, 1]], tallies: [0, 0], controller: 0, source_id: 10, actor: { type: "SubjectActs" }, candidate_objects: [] }), main: /death/i },
  { name: "SeparatePilesPartitionModal", waitingFor: ask("SeparatePilesPartition", { eligible: looked, remaining_subjects: [], completed: [], chooser: { kind: "Opponent" }, source_id: 10 }), main: /confirm|separate/i },
  { name: "SeparatePilesChoiceModal", waitingFor: ask("SeparatePilesChoice", { pending: [], current: { subject: 0, pile_a: looked.slice(0, 2), pile_b: looked.slice(2) }, source_id: 10 }), main: /pile/i },
  { name: "DiscardModal", waitingFor: ask("DiscardToHandSize", { count: 2, cards: hand }), main: /confirm|discard/i },
  { name: "DiscardModal, an effect", waitingFor: ask("DiscardChoice", { count: 1, cards: hand, source_id: 20, effect_kind: "Discard" }), main: /confirm|discard/i },
  { name: "DiscardModal, connive", waitingFor: ask("ConniveDiscard", { conniver_id: 10, source_id: 10, cards: hand, count: 1 }), main: /confirm|discard/i },
  { name: "DiscardModal, ward", waitingFor: ask("WardDiscardChoice", { cards: hand, pending_effect: {}, remaining: 1 }), main: /confirm|discard/i },
  { name: "PayCostDispatch, discard", waitingFor: ask("PayCost", { kind: { type: "Discard" }, choices: hand, count: 1, min_count: 1, resume: { type: "Spell", Spell: pending() } }), main: /confirm|discard/i },
  { name: "PayCostDispatch, exile from a graveyard", waitingFor: ask("PayCost", { kind: { type: "ExileFromZone", zone: "Graveyard" }, choices: [60, 61, 62], count: 2, min_count: 2, resume: { type: "Spell", Spell: pending() } }), main: /confirm|exile/i },
  { name: "PayCostDispatch, reveal", waitingFor: ask("PayCost", { kind: { type: "Reveal" }, choices: hand, count: 1, min_count: 1, resume: { type: "Spell", Spell: pending() } }), main: /confirm|reveal/i },
  { name: "PayCostDispatch, exile by mana value", waitingFor: ask("PayCost", { kind: { type: "ExileFromManaZone", zone: "Graveyard" }, choices: [60, 61, 62], count: 2, min_count: 1, resume: { type: "Spell", Spell: pending() } }), main: /confirm|exile/i },
  { name: "PayCostDispatch, remove counters", waitingFor: ask("PayCost", { kind: { type: "RemoveCounter", counter_type: { type: "Any" } as never, count: 1, selection: "SingleObject" as never }, choices: [12], count: 1, min_count: 1, resume: { type: "Spell", Spell: pending() } }), main: /confirm|remove|Tracker/i },
  { name: "PayCostDispatch, behold", waitingFor: ask("PayCost", { kind: { type: "Behold", action: "ChooseOrReveal" }, choices: [10, 52], count: 1, min_count: 1, resume: { type: "Spell", Spell: pending() } }), main: /confirm|behold/i },
  { name: "MultiTargetSelectionModal", waitingFor: ask("MultiTargetSelection", { legal_targets: [10, 11, 20], min_targets: 0, max_targets: 2, pending_ability: {} }), main: /confirm/i },
  { name: "ParadigmCastOfferModal", waitingFor: ask("CastOffer", { kind: { type: "Paradigm", offers: [60, 61] } }), main: /./ },
  { name: "PayManaAbilityManaModal", waitingFor: ask("PayManaAbilityMana", { options: [["Green"], ["White"]], pending_mana_ability: {} }), main: /./ },
  { name: "CollectEvidenceModal", waitingFor: ask("CollectEvidenceChoice", { minimum_mana_value: 6, cards: [60, 61, 62], resume: { type: "Resolution", data: { source_id: 10 } } }), main: /confirm|collect/i },
  { name: "PairChoiceModal", waitingFor: ask("PairChoice", { source_id: 10, choices: [11, 12] }), main: /./ },
  { name: "LegendChoiceModal", waitingFor: ask("ChooseLegend", { legend_name: "Omnath, Locus of Mana", candidates: [10, 11] }), state: { derived: { legend_candidate_identities: { 10: "Original", 11: "TokenCopy" } } }, main: /Omnath/ },
  { name: "RevealUntilKeptChoiceModal", waitingFor: ask("RevealUntilKeptChoice", { hit_card: 101, source_id: 10, accept_zone: "Battlefield", decline_zone: "Hand", enter_tapped: false, enters_attacking: false, revealed_misses: [100, 102], rest_destination: "Library" }), main: /battlefield/i },
  { name: "RepeatDecisionModal", waitingFor: ask("RepeatDecision", { ability: {} }), main: /repeat|yes/i },
  { name: "HeroEventModal", waitingFor: ask("HeroEventChoice", { event: { type: "Smackdown" }, event_id: 90, cards: [10, 11], count: 1, copies_pending: 0 } as never), main: /./ },
  { name: "DamageAssignmentModal", waitingFor: ask("AssignCombatDamage", { attacker_id: 10, total_damage: 12, blockers: [{ blocker_id: 20, lethal_minimum: 4 }, { blocker_id: 21, lethal_minimum: 5 }], trample: "Standard", defending_player: 1 } as never), state: { derived: { combat_damage_normal_total: 12, attack_targets: { 10: { type: "Player", data: 1 } } } }, main: /confirm|assign/i },
  { name: "BlockerDamageAssignmentModal", waitingFor: ask("AssignBlockerDamage", { blocker_id: 11, total_damage: 6, attackers: [20, 21] }), main: /confirm|assign/i },
  { name: "DistributeAmongModal", waitingFor: ask("DistributeAmong", { total: 5, targets: [obj(20), obj(21), { Player: 1 }], unit: { type: "Damage" } }), main: /confirm/i },
  { name: "MoveCountersDistributionModal", waitingFor: ask("MoveCountersDistribution", { source_id: 12, available: [["P1P1", 2]], destinations: [10, 11], pending_effect: {} }), main: /confirm|move/i },
  { name: "RemoveCountersModal", waitingFor: ask("RemoveCountersChoice", { available: [{ object_id: 12, counters: [["P1P1", 2]] }], max_total: 2, pending_effect: {} }), main: /./ },
  { name: "RetargetChoiceModal", waitingFor: ask("RetargetChoice", { stack_entry_index: 0, scope: { type: "All" }, current_targets: [obj(10), obj(11)], slots: [{ path: [], slot: 0 }, { path: [], slot: 1 }], slot_pools: [[obj(10), obj(20)], [obj(11), obj(21)]], legal_new_targets: [obj(20), obj(21)] }), main: /confirm/i },
  { name: "ProliferateModal", waitingFor: ask("ProliferateChoice", { eligible: [obj(12), { Player: 1 }] }), main: /confirm|proliferate/i },
  { name: "ProliferateModal, time travel", waitingFor: ask("TimeTravelChoice", { eligible: [obj(12), obj(11)], phase: "Remove" }), main: /confirm|time|done|skip/i },
  { name: "ProliferateModal, chosen objects", waitingFor: ask("ChooseObjectsSelection", { eligible: [obj(10), obj(11), obj(12)], min: 1, max: 2 }), main: /confirm/i },
  { name: "CategoryChoiceModal", waitingFor: ask("CategoryChoice", { target_player: 0, categories: ["Creature", "Land"], eligible_per_category: [[10, 11], [30]], source_id: 20, remaining_players: [], all_kept: [], scoped_players: [0] }), main: /confirm/i },
  { name: "EachPlayerCopyChosenModal", waitingFor: ask("EachPlayerCopyChosenSelection", { eligible: [obj(10), obj(11)], min: 1, max: 1, choose_filter: {} as never, source_id: 20, source_controller: 1, remaining_players: [], all_choices: [], scoped_players: [0] }), main: /./ },
  { name: "ManifestDreadModal", waitingFor: ask("ManifestDreadChoice", { cards: looked.slice(0, 2), source_id: 10 }), main: /confirm|manifest/i },
  { name: "DungeonChoiceModal", waitingFor: ask("ChooseDungeon", { options: [dungeon, { ...dungeon, dungeon: "TombOfAnnihilation", name: "Tomb of Annihilation" }] }), main: /Lost Mine/ },
  { name: "RoomChoiceModal", waitingFor: ask("ChooseDungeonRoom", { dungeon: "LostMineOfPhandelver", dungeon_name: "Lost Mine of Phandelver", options: rooms }), main: /Goblin Lair/ },
  { name: "LearnModal", waitingFor: ask("LearnChoice", { hand_cards: hand }), main: /discard|rummage/i },
  { name: "ManaColorChoiceModal", waitingFor: ask("ChooseManaColor", { choice: { type: "SingleColor", data: { options: ["White", "Blue", "Green"] } }, context: { type: "ManaAbility", data: {} } }), main: /green/i },
  { name: "SpecializeColorModal", waitingFor: ask("SpecializeColor", { object_id: 10, options: ["White", "Green"] }), main: /green/i },
  { name: "RoomDoorChoiceModal", waitingFor: ask("ChooseRoomDoor", { object_id: 11, options: [[{ type: "Unlock" }, "Left"], [{ type: "Unlock" }, "Right"]] }), main: /./ },
  { name: "NamedChoiceModal, a player", waitingFor: ask("NamedChoice", { choice_type: "Player", options: ["0", "1", "2", "3"], source_id: 10 } as never), main: /Opponent 1/ },
];

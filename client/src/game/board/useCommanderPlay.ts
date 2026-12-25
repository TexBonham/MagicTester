import { useMemo } from "react";

import type { ObjectAction, ObjectId, PlayerId } from "../../adapter/types.ts";
import { useCanActForWaitingState } from "../../hooks/usePlayerId.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { useUiStore } from "../../stores/uiStore.ts";
import {
  collectObjectActions,
  deriveActivationAffordances,
  resolveSingleActionDispatch,
} from "../../viewmodel/cardActionChoice.ts";
import { commandZoneLeaders } from "../../viewmodel/commanderColumn.ts";
import { dispatchAction } from "../dispatch.ts";

/** What the engine offers for a commander in the command zone right now. */
export interface CommanderOffer {
  cast: ObjectAction | null;
  /** One action for each attacker that can come back in the commander's place. */
  ninjutsu: ObjectAction[];
}

export interface CommanderPlay {
  /** Uses ninjutsu where it is offered (or asks which attacker comes back), else casts the commander. */
  play(objectId: ObjectId): void;
  playable(objectId: ObjectId): boolean;
  offer(objectId: ObjectId): CommanderOffer;
}

const NO_OFFER: CommanderOffer = { cast: null, ninjutsu: [] };

/** Playing the commanders (and signature spells) that `playerId` has in the command zone. */
export function useCommanderPlay(playerId: PlayerId): CommanderPlay {
  const gameState = useGameStore((s) => s.gameState);
  const waitingFor = useGameStore((s) => s.waitingFor);
  const legalActionsByObject = useGameStore((s) => s.legalActionsByObject);
  const canActForWaitingState = useCanActForWaitingState();

  return useMemo(() => {
    // THE single authority — the same one the emblem chip adopts one file over.
    // `castAction !== null` / `ninjutsuActions.length > 0` were raw-bucket tests
    // with NEITHER a `WaitingFor` gate NOR a seat gate, and `PlayerArea` renders a
    // `<CommanderCardZone playerId={opponentId}/>` from the same `CommandDock`
    // subtree for every seat. In local/AI mode `legalActionsByObject` is computed
    // for the STATE's priority player rather than the viewer, so an opponent's
    // commander chip was clickable — and dispatched — from this seat.
    //
    // Only the non-mana ring is consulted: CastSpell and ActivateNinjutsu are both
    // non-mana, so CR 113.3b ("whenever they have priority") is the whole gate.
    // The mana ring would be dead weight here — a command-zone card publishes no
    // mana action — and consulting it would re-open the cast affordance during a
    // cost-payment prompt.
    const { activatableObjectIds } = deriveActivationAffordances(
      waitingFor,
      canActForWaitingState,
      legalActionsByObject,
      gameState?.objects,
    );
    // Engine authority (GameAction::source_object): both CastSpell (cast from the
    // command zone) and ActivateNinjutsu (commander ninjutsu, CR 702.49d) anchor
    // to the commander's id, so the map lookup surfaces every action the engine
    // legally offers for it — no client-side legality inference.
    const offers = new Map<ObjectId, CommanderOffer>();
    for (const { id } of gameState ? commandZoneLeaders(gameState, playerId) : []) {
      if (!activatableObjectIds.has(id)) continue;
      const actions = collectObjectActions(legalActionsByObject, id);
      offers.set(id, {
        cast: actions.find((action) => action.type === "CastSpell") ?? null,
        ninjutsu: actions.filter((action) => action.type === "ActivateNinjutsu"),
      });
    }
    const offer = (objectId: ObjectId) => offers.get(objectId) ?? NO_OFFER;

    return {
      offer,
      playable: (objectId) => offer(objectId).cast !== null || offer(objectId).ninjutsu.length > 0,
      play: (objectId) => {
        const { cast, ninjutsu } = offer(objectId);
        if (ninjutsu.length === 0) {
          if (cast) dispatchAction(cast);
          return;
        }
        // CR 702.49d: commander ninjutsu returns an unblocked attacker and puts this
        // commander onto the battlefield tapped and attacking. The engine emits one
        // ActivateNinjutsu per returnable attacker; route through the shared dispatch
        // authority so a lone option fires only when confirmation is off, mirroring
        // hand-zone ninjutsu (`useHandPlay`).
        const auto = resolveSingleActionDispatch(ninjutsu, gameState?.objects[objectId]);
        if (auto) dispatchAction(auto);
        else useUiStore.getState().setPendingAbilityChoice({ objectId, actions: ninjutsu });
      },
    };
  }, [canActForWaitingState, gameState, legalActionsByObject, playerId, waitingFor]);
}

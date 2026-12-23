import type { GameObject } from "../adapter/types.ts";

export interface ReportIdentity {
  oracleId: string;
  faceName: string;
  /** Displayed + reported name, and the key used for parse lookup. */
  name: string;
  isEmblem: boolean;
}

/**
 * The card identity a row displays, reports, and dedups on. For normal objects
 * that's the printed card; for emblems it's the SOURCE card. CR 114.5: an emblem
 * isn't represented by a card and the engine names every emblem literally
 * "Emblem" (`create_emblem.rs`), so keying on `obj.name` would collapse all
 * emblems into one meaningless row and fail the parse lookup. Instead we key on
 * `emblem_source` — the planeswalker whose ultimate made it — which carries a
 * real name (and usually a real `oracle_id`) that resolves for parse coverage.
 * `oracleId` stays empty for emblems so their reports don't merge with reports
 * of the source card itself.
 */
export function reportIdentity(obj: GameObject): ReportIdentity {
  if (obj.is_emblem) {
    const source = obj.emblem_source;
    return { oracleId: "", faceName: "", name: source?.name ?? obj.name, isEmblem: true };
  }
  return {
    oracleId: obj.printed_ref?.oracle_id ?? "",
    faceName: obj.printed_ref?.face_name ?? "",
    name: obj.name,
    isEmblem: false,
  };
}

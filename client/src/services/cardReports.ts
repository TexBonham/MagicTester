import { clear, createStore, get, keys, type UseStore } from "idb-keyval";

/** A card that behaved wrongly in a solo game, with the game as it stood at that moment. */
export interface CardReport {
  card: string;
  turn: number;
  note: string;
  /** ISO time. */
  savedAt: string;
  /** The commit that the app was built from: a later build may have the card right. */
  build: string;
  /**
   * The engine's own exported game (`EngineAdapter.exportPersistenceState`), the form that undo and
   * saved games restore. Pasted into the home page's Load Game State, it opens the reported moment.
   */
  state: string;
}

// A game is about 4 MB of JSON, near the whole of what localStorage holds. The reports have a store
// of their own because they belong to no game: clearing a game leaves them alone.
let connection: UseStore | undefined;

const reportStore: UseStore = async (mode, use) => {
  connection ??= createStore("phase-card-reports", "phase-card-reports");
  try {
    return await connection(mode, use);
  } catch (error) {
    // A store whose database did not open never opens it again: the next try needs a new one.
    connection = undefined;
    throw error;
  }
};

/**
 * Keep a report. Rejects when the browser did not store it, so that the caller can say so.
 * Reports saved in the same millisecond are kept apart, and keys sort by time.
 */
export async function saveCardReport(report: CardReport): Promise<void> {
  await reportStore("readwrite", (store) => new Promise<void>((resolve, reject) => {
    // Space is counted when the transaction ends, so only its abort tells that the storage is full.
    store.transaction.oncomplete = () => resolve();
    store.transaction.onabort = () => reject(store.transaction.error ?? new Error("The report was not stored"));
    store.put(report, `${report.savedAt} ${crypto.randomUUID()}`);
  }));
}

/** Whether a report could not be saved because the browser has no room left for this app. */
export function isStorageFull(error: unknown): boolean {
  return error instanceof DOMException && error.name === "QuotaExceededError";
}

export async function countCardReports(): Promise<number> {
  return (await keys(reportStore)).length;
}

/** Every report, oldest first, as one JSON file. Read one at a time: together they can fill the memory. */
export async function exportCardReports(): Promise<Blob> {
  const parts: BlobPart[] = [];
  for (const key of await keys(reportStore)) {
    const report = await get<CardReport>(key, reportStore);
    parts.push(parts.length === 0 ? "[" : ",\n", new Blob([JSON.stringify(report)]));
  }
  return new Blob(parts.length === 0 ? ["[]"] : [...parts, "]"], { type: "application/json" });
}

export async function deleteCardReports(): Promise<void> {
  await clear(reportStore);
}

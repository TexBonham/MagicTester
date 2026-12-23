import "fake-indexeddb/auto";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type * as CardReports from "../cardReports";
import type { CardReport } from "../cardReports";

/** The module as a freshly loaded page has it: only what was stored is left. */
async function reloaded(): Promise<typeof CardReports> {
  vi.resetModules();
  return import("../cardReports");
}

function report(card: string, savedAt = "2026-12-22T10:00:00.000Z"): CardReport {
  return { card, turn: 3, note: `${card} drew no card`, savedAt, build: "0a1b2c3", state: `{"state":{"seen":"${card}"}}` };
}

async function exported(reports: typeof CardReports): Promise<CardReport[]> {
  return JSON.parse(await (await reports.exportCardReports()).text()) as CardReport[];
}

beforeEach(async () => {
  await (await reloaded()).deleteCardReports();
});

describe("card reports", () => {
  it("keeps a saved report over a reload", async () => {
    await (await reloaded()).saveCardReport(report("Sol Ring"));

    const after = await reloaded();
    expect(await after.countCardReports()).toBe(1);
    expect(await exported(after)).toEqual([report("Sol Ring")]);
  });

  it("exports every report, oldest first, in one JSON file", async () => {
    const reports = await reloaded();
    const saved = [
      report("Sol Ring", "2026-12-22T10:00:00.000Z"),
      report("Brainstorm", "2026-12-22T10:05:00.000Z"),
      // Two reports can fall in the same millisecond and about the same card.
      report("Brainstorm", "2026-12-22T10:05:00.000Z"),
      report("Arcane Signet", "2026-12-23T09:00:00.000Z"),
    ];
    for (const entry of [saved[3], saved[0], saved[1], saved[2]]) await reports.saveCardReport(entry);

    expect((await reports.exportCardReports()).type).toBe("application/json");
    expect(await exported(reports)).toEqual(saved);
  });

  it("exports an empty list when there is no report", async () => {
    expect(await exported(await reloaded())).toEqual([]);
  });

  it("deletes every report", async () => {
    const reports = await reloaded();
    await reports.saveCardReport(report("Sol Ring"));
    await reports.saveCardReport(report("Brainstorm"));

    await reports.deleteCardReports();

    expect(await reports.countCardReports()).toBe(0);
  });

  it("rejects, with the browser's reason, when the storage has no room", async () => {
    const reports = await reloaded();
    await reports.saveCardReport(report("Sol Ring"));
    // The browser accepts the write and aborts its transaction at the end, which is when it counts the space.
    const { put } = IDBObjectStore.prototype;
    const noRoom = vi.spyOn(IDBObjectStore.prototype, "put").mockImplementation(function (this: IDBObjectStore, ...args) {
      const request = put.apply(this, args);
      const { transaction } = this;
      request.addEventListener("success", () => {
        Object.defineProperty(transaction, "error", { value: new DOMException("", "QuotaExceededError") });
        transaction.abort();
      });
      return request;
    });

    const failure: unknown = await reports.saveCardReport(report("Brainstorm")).then(() => "saved", (error: unknown) => error);
    noRoom.mockRestore();

    expect(reports.isStorageFull(failure)).toBe(true);
    expect(await exported(reports)).toEqual([report("Sol Ring")]);
  });

  it("opens the storage again after the browser refused to open it once", async () => {
    const reports = await reloaded();
    vi.spyOn(indexedDB, "open").mockImplementationOnce(() => {
      const request = {} as IDBOpenDBRequest;
      queueMicrotask(() => {
        Object.defineProperty(request, "error", { value: new DOMException("", "UnknownError") });
        request.onerror?.(new Event("error"));
      });
      return request;
    });

    await expect(reports.saveCardReport(report("Sol Ring"))).rejects.toThrow();
    await reports.saveCardReport(report("Sol Ring"));

    expect(await reports.countCardReports()).toBe(1);
  });

  it("does not take another failure for a full storage", async () => {
    const reports = await reloaded();
    expect(reports.isStorageFull(new DOMException("", "InvalidStateError"))).toBe(false);
    expect(reports.isStorageFull(null)).toBe(false);
  });
});

import { describe, expect, test } from "bun:test";
import {
  difficultyOptions,
  parseReserveTickets,
  readTotalAssaultConfig,
  serializeTotalAssaultConfig,
  totalAssaultDifficulties,
  totalAssaultMode,
  unfinishedAction,
} from "../../src/features/totalAssault";
import {
  ConfigurationHistory,
  type ConfigurationValues,
} from "../../src/shared/ConfigurationHistory";
import { epochSecondsToMs } from "../../src/shared/GlobalUtilities";

const defaults = {
  totalForceFightMode: "manual_only",
  totalForceFightDifficulty: "NORMAL",
  totalForceFightManualDifficulty: "INSANE",
  totalForceFightReserveTickets: 3,
  totalForceFightUnfinishedAction: "pause",
  totalForceFightCollectAccumulatedReward: true,
  totalForceFightCollectSeasonReward: true,
} as const;

describe("Total Assault configuration", () => {
  test("uses safe defaults and preserves explicit choices", () => {
    expect(readTotalAssaultConfig({})).toEqual({ ...defaults, totalForceFightReserveTickets: "3" });
    for (const value of ["", "AUTO", "unexpected", null, false, 1]) {
      expect(totalAssaultMode(value)).toBe("manual_only");
      expect(unfinishedAction(value)).toBe("pause");
    }
    const snapshot = {
      ...defaults,
      totalForceFightMode: "manual_high",
      totalForceFightUnfinishedAction: "cancel",
      totalForceFightReserveTickets: 0,
      totalForceFightCollectAccumulatedReward: false,
      totalForceFightCollectSeasonReward: false,
    } as const;
    expect(serializeTotalAssaultConfig(readTotalAssaultConfig(snapshot), snapshot)).toEqual(
      snapshot
    );
  });

  test("keeps the server order and does not offer one selector's legacy tier in the other", () => {
    const catalog = totalAssaultDifficulties(["HARD", "VERYHARD", "HARD", "", 1, " ", "NEW"]);
    expect(catalog).toEqual(["HARD", "VERYHARD", "NEW"]);
    expect(difficultyOptions(catalog, "HARD").map(({ label }) => label)).toEqual([
      "Hard",
      "VeryHard",
      "NEW",
    ]);
    expect(difficultyOptions(catalog, "OLD").map(({ value }) => value)).toEqual([
      ...catalog,
      "OLD",
    ]);
    expect(difficultyOptions(totalAssaultDifficulties(null), "INSANE")).toEqual([
      { value: "INSANE", label: "Insane" },
    ]);
  });

  test("normalizes negative reserves and accepts gifted tickets without a six-ticket cap", () => {
    for (const count of [-99, -1, 0, 3, 9, 12]) {
      const expected = Math.max(count, -1);
      const draft = readTotalAssaultConfig({ totalForceFightReserveTickets: count });
      expect(draft.totalForceFightReserveTickets).toBe(String(expected));
      const patch = serializeTotalAssaultConfig(
        { ...draft, totalForceFightReserveTickets: String(count) },
        defaults
      );
      expect(patch.totalForceFightReserveTickets).toBe(expected);
    }
    for (const value of ["", "-", " ", "1.5", "-0.5", "1e3", "0x10", "9007199254740992"]) {
      expect(parseReserveTickets(value)).toBeNull();
      const patch = serializeTotalAssaultConfig(
        { ...readTotalAssaultConfig({}), totalForceFightReserveTickets: value },
        defaults
      );
      expect(patch).not.toHaveProperty("totalForceFightReserveTickets");
      expect(patch.totalForceFightMode).toBe("manual_only");
    }
  });

  test("never creates missing keys on a legacy or partially upgraded backend", () => {
    const draft = readTotalAssaultConfig(defaults);
    const legacy = { totalForceFightDifficulty: "HARD" };
    expect(serializeTotalAssaultConfig(draft, {})).toEqual({});
    expect(serializeTotalAssaultConfig(draft, legacy)).toEqual({
      totalForceFightDifficulty: "NORMAL",
    });
    expect(
      serializeTotalAssaultConfig(draft, { ...legacy, totalForceFightCollectSeasonReward: false })
    ).toEqual({
      totalForceFightDifficulty: "NORMAL",
      totalForceFightCollectSeasonReward: true,
    });
  });

  test("a season refresh preserves pending edits and stays out of undo and redo patches", () => {
    const snapshot = {
      ...defaults,
      total_assault: { open: "open" },
      totalForceFightFormation: "1",
    } as const;
    const initial = readTotalAssaultConfig(snapshot);
    expect(serializeTotalAssaultConfig(initial, snapshot)).toEqual(defaults);
    const writes: ConfigurationValues[] = [];
    const history = new ConfigurationHistory({
      persist: (_, patch) => writes.push(patch),
      schedule: () => 0,
      cancel: () => {},
    });
    history.ensure("id", "tactical", initial, (value) =>
      serializeTotalAssaultConfig(value, snapshot)
    );
    history.update("id", "tactical", { ...initial, totalForceFightMode: "auto" });
    history.syncSource(
      "id",
      "tactical",
      readTotalAssaultConfig({
        ...snapshot,
        total_assault: { open: "off_season", next_open_time: 1_800_000_000 },
      })
    );
    expect(writes).toEqual([]);
    history.flush("id");
    history.undo("id");
    history.redo("id");
    expect(writes).toEqual([
      { totalForceFightMode: "auto" },
      { totalForceFightMode: "manual_only" },
      { totalForceFightMode: "auto" },
    ]);
  });

  test("converts epoch seconds once and ignores missing or invalid dates", () => {
    expect(epochSecondsToMs(1_800_000_000)).toBe(1_800_000_000_000);
    for (const seconds of [undefined, -1, 0, NaN, Infinity, 1e15]) {
      expect(epochSecondsToMs(seconds)).toBeUndefined();
    }
  });
});

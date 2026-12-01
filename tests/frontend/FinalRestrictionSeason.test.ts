import { describe, expect, test } from "bun:test";
import { getFinalRestrictionSeason } from "../../src/features/finalRestrictionSeason";

const now = 1_800_000_000_000;
const startsAt = now - 86_400_000;
const endsAt = now + 86_400_000;
const nextOpensAt = now + 172_800_000;

describe("Final Restriction Release season status", () => {
  test("shows unrecorded for an older backend or an unused profile", () => {
    expect(getFinalRestrictionSeason(undefined, now)).toEqual({ phase: "unrecorded" });
    expect(getFinalRestrictionSeason({ open: "", passed_stage: -1 }, now)).toEqual({
      phase: "unrecorded",
    });
  });

  test("uses the active season window and discards the off-season opening", () => {
    expect(
      getFinalRestrictionSeason(
        {
          open: "Open",
          start_time: startsAt / 1000,
          end_time: endsAt / 1000,
          passed_stage: 62,
          next_open_time: nextOpensAt / 1000,
        },
        now
      )
    ).toEqual({ phase: "active", startsAt, endsAt, highestStage: 62 });
  });

  test("marks an observed season as expired when its end time is reached", () => {
    expect(
      getFinalRestrictionSeason(
        {
          open: "Open",
          start_time: startsAt / 1000,
          end_time: now / 1000,
          passed_stage: 124,
          next_open_time: nextOpensAt / 1000,
        },
        now
      )
    ).toEqual({ phase: "expired", startsAt, endsAt: now, highestStage: 124 });
  });

  test("shows a future off-season opening and preserves a recorded zero-stage result", () => {
    expect(
      getFinalRestrictionSeason(
        {
          open: "Close",
          start_time: startsAt / 1000,
          end_time: endsAt / 1000,
          next_open_time: nextOpensAt / 1000,
          passed_stage: 0,
        },
        now
      )
    ).toEqual({ phase: "offSeason", nextOpensAt, highestStage: 0 });
  });

  test("waits for detection when the off-season opening is missing or stale", () => {
    for (const next_open_time of [
      undefined,
      -1,
      0,
      NaN,
      Infinity,
      (now - 1000) / 1000,
      now / 1000,
    ]) {
      const season = getFinalRestrictionSeason(
        { open: "Close", next_open_time, passed_stage: -1 },
        now
      );
      expect(season.phase).toBe("offSeason");
      expect(season.nextOpensAt).toBeUndefined();
      expect(season.highestStage).toBeUndefined();
    }
  });

  test("rejects invalid timestamps and out-of-range stage values", () => {
    expect(getFinalRestrictionSeason({ open: "Open", end_time: 1e15 }, now)).toEqual({
      phase: "unrecorded",
    });
    const season = getFinalRestrictionSeason(
      {
        open: "Open",
        start_time: nextOpensAt / 1000,
        end_time: endsAt / 1000,
        passed_stage: 125,
      },
      now
    );
    expect(season.phase).toBe("active");
    expect(season.startsAt).toBeUndefined();
    expect(season.highestStage).toBeUndefined();
  });
});

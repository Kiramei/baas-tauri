import type { FinalRestrictionRlsStatus } from "@/types/dynamic";

export const FINAL_RESTRICTION_MAX_STAGE = 124;

interface FinalRestrictionSeason {
  phase: "unrecorded" | "active" | "expired" | "offSeason";
  highestStage?: number;
  startsAt?: number;
  endsAt?: number;
  nextOpensAt?: number;
}

function toTimestamp(seconds: number | undefined): number | undefined {
  if (typeof seconds !== "number" || seconds <= 0) return undefined;
  const milliseconds = seconds * 1000;
  return Number.isFinite(new Date(milliseconds).getTime()) ? milliseconds : undefined;
}

export function getFinalRestrictionSeason(
  status: FinalRestrictionRlsStatus | undefined,
  now: number
): FinalRestrictionSeason {
  const stage = status?.passed_stage;
  const highestStage =
    typeof stage === "number" &&
    Number.isInteger(stage) &&
    stage >= 0 &&
    stage <= FINAL_RESTRICTION_MAX_STAGE
      ? stage
      : undefined;

  if (status?.open === "Close") {
    const nextOpensAt = toTimestamp(status.next_open_time);
    return {
      phase: "offSeason",
      highestStage,
      nextOpensAt: nextOpensAt !== undefined && nextOpensAt > now ? nextOpensAt : undefined,
    };
  }

  const endsAt = toTimestamp(status?.end_time);
  if (status?.open !== "Open" || endsAt === undefined) return { phase: "unrecorded" };

  const startsAt = toTimestamp(status.start_time);
  return {
    phase: endsAt > now ? "active" : "expired",
    highestStage,
    startsAt: startsAt !== undefined && startsAt <= endsAt ? startsAt : undefined,
    endsAt,
  };
}

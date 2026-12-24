import type { DynamicConfig } from "@/types/dynamic";
import { supportedConfigurationPatch } from "./upstreamConfig";

const DIFFICULTY_LABELS = new Map([
  ["NORMAL", "Normal"],
  ["HARD", "Hard"],
  ["VERYHARD", "VeryHard"],
  ["HARDCORE", "Hardcore"],
  ["EXTREME", "Extreme"],
  ["INSANE", "Insane"],
  ["TORMENT", "Torment"],
  ["LUNATIC", "Lunatic"],
]);

export function totalAssaultDifficulties(catalog: unknown): string[] {
  if (!Array.isArray(catalog)) return [];
  return [
    ...new Set(
      catalog.filter((value): value is string => typeof value === "string" && !!value.trim())
    ),
  ];
}

// Keep a saved, out-of-catalog difficulty visible only in its own selector.
export function difficultyOptions(difficulties: string[], selected: string) {
  const choices = difficulties.includes(selected) ? difficulties : [...difficulties, selected];
  return choices.map((value) => ({
    value,
    label: DIFFICULTY_LABELS.get(value) ?? value,
  }));
}

export function totalAssaultMode(
  value: unknown
): NonNullable<DynamicConfig["totalForceFightMode"]> {
  return value === "auto" || value === "manual_high" ? value : "manual_only";
}

export function unfinishedAction(
  value: unknown
): NonNullable<DynamicConfig["totalForceFightUnfinishedAction"]> {
  return value === "cancel" ? "cancel" : "pause";
}

export function parseReserveTickets(value: unknown): number | null {
  if (typeof value !== "number" && (typeof value !== "string" || !/^-?\d+$/.test(value)))
    return null;
  const count = Number(value);
  return Number.isSafeInteger(count) ? Math.max(-1, count) : null;
}

export function readTotalAssaultConfig(settings: Partial<DynamicConfig>) {
  const difficulty = (value: unknown, fallback: string) =>
    typeof value === "string" && value.trim() ? value : fallback;
  return {
    totalForceFightMode: totalAssaultMode(settings.totalForceFightMode),
    totalForceFightDifficulty: difficulty(settings.totalForceFightDifficulty, "NORMAL"),
    totalForceFightManualDifficulty: difficulty(settings.totalForceFightManualDifficulty, "INSANE"),
    totalForceFightReserveTickets: String(
      parseReserveTickets(settings.totalForceFightReserveTickets) ?? 3
    ),
    totalForceFightUnfinishedAction: unfinishedAction(settings.totalForceFightUnfinishedAction),
    totalForceFightCollectAccumulatedReward:
      settings.totalForceFightCollectAccumulatedReward ?? true,
    totalForceFightCollectSeasonReward: settings.totalForceFightCollectSeasonReward ?? true,
  };
}

export function serializeTotalAssaultConfig(
  draft: ReturnType<typeof readTotalAssaultConfig>,
  snapshot: object
) {
  const { totalForceFightReserveTickets, ...settings } = draft;
  const count = parseReserveTickets(totalForceFightReserveTickets);
  // Incomplete input stays local without blocking a switch back to manual play.
  return supportedConfigurationPatch(
    count === null ? settings : { ...settings, totalForceFightReserveTickets: count },
    snapshot
  );
}

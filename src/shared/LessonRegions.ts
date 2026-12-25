import type { DynamicConfig, LessonEachRegionObjectPriority as Level } from "../types/dynamic";
import type { StaticConfig } from "../types/static";
import { serverMapSpec } from "./GlobalUtilities";

export const lessonLevels: Level[] = ["primary", "normal", "advanced", "superior"];
export const lessonRegionFields = [
  "lesson_region_catalog",
  "lesson_times",
  "lesson_each_region_object_priority",
] as const;

export type LessonPlan = Pick<DynamicConfig, (typeof lessonRegionFields)[number]>;

const validCount = (n: unknown): n is number =>
  typeof n === "number" && Number.isInteger(n) && n >= 0 && n <= 99;
const validLevels = (row: unknown): row is Level[] =>
  Array.isArray(row) && row.every((level) => lessonLevels.includes(level));
const validNames = (names: unknown): names is string[] =>
  Array.isArray(names) && names.every((name) => typeof name === "string" && name.length > 0);

/** Never assign a saved row to a different campus just because its position still exists. */
export function getLessonState(settings: Partial<DynamicConfig>, resources: Partial<StaticConfig>) {
  const catalog = resources.lesson_region_name?.[serverMapSpec[settings.server ?? ""]];
  const names = validNames(catalog) ? catalog : [];
  // Older backends reject unknown keys and have no way to hold a pending review.
  const supported = Object.hasOwn(settings, "lesson_region_catalog");
  const saved = supported ? settings.lesson_region_catalog : names;
  const snapshot = validNames(saved) ? saved : [];
  const times = Array.isArray(settings.lesson_times) ? settings.lesson_times : [];
  const tiers = Array.isArray(settings.lesson_each_region_object_priority)
    ? settings.lesson_each_region_object_priority
    : [];
  const previous = names.map((name) => {
    const index = snapshot.indexOf(name);
    return index === snapshot.lastIndexOf(name) && names.indexOf(name) === names.lastIndexOf(name)
      ? index
      : -1;
  });
  const needsReview =
    supported &&
    names.length > 0 &&
    (snapshot.length !== names.length ||
      times.length !== names.length ||
      tiers.length !== names.length ||
      previous.some(
        (old, index) => old !== index || !validCount(times[old]) || !validLevels(tiers[old])
      ));
  const unmatched = Array.from(
    { length: Math.max(snapshot.length, times.length, tiers.length) },
    (_, index) => index
  ).filter(
    (index) => !previous.includes(index) || !validCount(times[index]) || !validLevels(tiers[index])
  );
  const suggested: LessonPlan = {
    ...(supported ? { lesson_region_catalog: names } : {}),
    lesson_times: previous.map((old) => (validCount(times[old]) ? times[old] : 0)),
    lesson_each_region_object_priority: previous.map((old) =>
      validLevels(tiers[old]) ? [...tiers[old]] : [...lessonLevels]
    ),
  };
  return { names, snapshot, times, tiers, previous, suggested, needsReview, unmatched };
}

export type LessonState = ReturnType<typeof getLessonState>;

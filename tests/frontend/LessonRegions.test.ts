import { describe, expect, test } from "bun:test";
import {
  ConfigurationHistory,
  type ConfigurationValues,
} from "../../src/shared/ConfigurationHistory";
import { pendingReviews } from "../../src/shared/ConfigReviews";
import {
  getLessonState,
  lessonLevels,
  lessonRegionFields,
  type LessonPlan,
} from "../../src/shared/LessonRegions";
import type { DynamicConfig } from "../../src/types/dynamic";

const old: LessonPlan = {
  lesson_region_catalog: ["沙勒业务区", "春叶原"],
  lesson_times: [0, 4],
  lesson_each_region_object_priority: [[], ["advanced", "primary"]],
};
const profile = { ...old, server: "B服" };
const resources = (CN: string[]) => ({
  lesson_region_name: {
    CN,
    JP: ["シャーレオフィス", "春葉原"],
    "Global_en-us": ["Schale Office", "Wildhunt"],
    "Global_zh-tw": [],
    "Global_ko-kr": [],
  },
});
const updated = resources(["春叶原", "狂猎综合艺术地区", "沙勒业务区"]);

describe("lesson region confirmation", () => {
  test("retains zero, tier order and empty tiers by name and never schedules an insertion", () => {
    const state = getLessonState(profile, updated);
    expect(state.needsReview).toBe(true);
    expect(state.previous).toEqual([1, -1, 0]);
    expect(state.unmatched).toEqual([]);
    expect(state.suggested).toEqual({
      lesson_region_catalog: updated.lesson_region_name.CN,
      lesson_times: [4, 0, 0],
      lesson_each_region_object_priority: [["advanced", "primary"], lessonLevels, []],
    });
    expect(getLessonState({ ...profile, ...state.suggested }, updated).needsReview).toBe(false);
    expect(profile.lesson_times).toEqual([0, 4]);
  });

  test("detects same-length moves, replacements, removals and server changes", () => {
    const moved = getLessonState(profile, resources(["春叶原", "沙勒业务区"]));
    expect(moved.needsReview).toBe(true);
    expect(moved.suggested.lesson_times).toEqual([4, 0]);
    const removed = getLessonState(profile, resources(["沙勒业务区"]));
    expect(removed.unmatched).toEqual([1]);
    const renamed = getLessonState(profile, resources(["沙勒业务区", "新校区"]));
    expect(renamed.unmatched).toEqual([1]);
    expect(renamed.suggested.lesson_times).toEqual([0, 0]);
    const switched = getLessonState({ ...profile, server: "日服" }, updated);
    expect(switched.needsReview).toBe(true);
    expect(switched.unmatched).toEqual([0, 1]);
    expect(switched.suggested.lesson_times).toEqual([0, 0]);
    for (const server of ["国际服", "韩国ONE", "Steam国际服"]) {
      const global = {
        ...profile,
        server,
        lesson_region_catalog: updated.lesson_region_name["Global_en-us"],
      };
      expect(getLessonState(global, updated).needsReview).toBe(false);
    }
  });

  test("keeps incomplete legacy and ambiguous records available for manual review", () => {
    for (const lesson_region_catalog of [[], ["春叶原", "春叶原"]]) {
      const state = getLessonState({ ...profile, lesson_region_catalog }, updated);
      expect(state.needsReview).toBe(true);
      expect(state.unmatched).toEqual([0, 1]);
      expect(state.times).toEqual([0, 4]);
      expect(state.suggested.lesson_times).toEqual([0, 0, 0]);
    }
    const bad = getLessonState(
      { ...profile, lesson_times: [100, -1] },
      resources(old.lesson_region_catalog!)
    );
    expect(bad.unmatched).toEqual([0, 1]);
    expect(bad.suggested.lesson_times).toEqual([0, 0]);
    expect(bad.needsReview).toBe(true);
  });

  test("does not prompt on unloaded data or send a new key to an old backend", () => {
    expect(getLessonState(profile, {}).needsReview).toBe(false);
    const legacy = getLessonState({ server: "官服", lesson_times: [3, 0] }, updated);
    expect(legacy.needsReview).toBe(false);
    expect(legacy.suggested).not.toHaveProperty("lesson_region_catalog");
  });

  test("queues one profile and catalog version at a time alongside both shops", () => {
    const profiles = [
      { id: "a", name: "first" },
      { id: "b", name: "second" },
    ];
    const configs: Record<string, Partial<DynamicConfig>> = {
      a: { ...profile, TacticalChallengeShopList: [1], CommonShopList: [1] },
      b: profile,
    };
    const data = {
      ...updated,
      tactical_challenge_shop_price_list: {
        CN: [
          ["a", 1],
          ["b", 1],
        ] as [string, number][],
      },
      common_shop_price_list: {
        CN: [
          ["a", 1, "x"],
          ["b", 1, "x"],
        ] as [string, number, string][],
      },
    };
    const queue = pendingReviews(profiles, configs, data, {});
    expect(queue.map((r) => r.kind)).toEqual(["common", "tactical", "lesson", "lesson"]);
    const later = { "a:lesson": queue[2].signature };
    expect(pendingReviews(profiles, configs, data, later).map((r) => r.id)).toEqual([
      "a",
      "a",
      "b",
    ]);
    configs.a = { ...configs.a, lesson_times: [0, 9] };
    expect(pendingReviews(profiles, configs, data, later)).toHaveLength(4);
    expect(pendingReviews(profiles, configs, resources(["new"]), later)).toHaveLength(2);
  });

  test("sends the complete plan on edits, undo and redo, but not on unrelated changes", () => {
    const writes: ConfigurationValues[] = [];
    const history = new ConfigurationHistory({
      persist: (_, patch) => writes.push(patch),
      fieldGroups: [lessonRegionFields],
    });
    const initial = { ...old, lesson_relationship_first: false };
    history.ensure("a", "schedule", initial);
    const changed = { ...initial, lesson_times: [8, 2] };
    history.update("a", "schedule", changed);
    history.flush("a");
    history.undo("a");
    history.redo("a");
    history.update("a", "schedule", { ...changed, lesson_relationship_first: true });
    history.flush("a");
    const patch = { ...old, lesson_times: [8, 2] };
    expect(writes).toEqual([patch, old, patch, { lesson_relationship_first: true }]);
  });
});

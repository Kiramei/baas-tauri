import type { DynamicConfig } from "@/types/dynamic";
import type { JsonValue, PluginAction, PluginDescriptor } from "@/shared/Plugins";
import { isBuiltinTool, jsonRecord } from "@/shared/PluginTools";
import { readMainStoryRegions, type StageConfigDraft } from "./upstreamConfig";

export const AUTO_PUSH_PLUGIN_ID = "baas.auto-push";

export const AUTO_PUSH_ACTIONS = {
  start_normal_task: "normal",
  start_hard_task: "hard",
  start_main_story: "story",
  start_explore_activity_story: "activity_story",
  start_explore_activity_mission: "activity_mission",
  start_explore_activity_challenge: "activity_challenge",
  current_stage: "current_stage",
  current_story: "current_story",
} as const;

export type StageTask =
  | keyof typeof AUTO_PUSH_ACTIONS
  | "start_group_story"
  | "start_mini_story"
  | "start_event_recap_story";

export const AUTO_PUSH_FIELDS = {
  manual_boss: "manual_boss",
  explore_task_use_simple_mode: "simple_mode",
  explore_normal_task_list: "normal_stages",
  explore_hard_task_list: "hard_stages",
  main_story_regions: "story_episodes",
} as const satisfies Record<keyof StageConfigDraft, string>;

/** Newer backends accept a stage list on each run. Older ones only read the settings. */
export function autoPushStageField(action: PluginAction) {
  const field =
    action.id === "normal" ? "normal_stages" : action.id === "hard" ? "hard_stages" : undefined;
  return field && action.input_schema.properties?.[field]?.type === "string" ? field : undefined;
}

export function hasAutoPushEditor(plugin: PluginDescriptor) {
  const fields = plugin.settings_schema.properties;
  return (
    isBuiltinTool(plugin, AUTO_PUSH_PLUGIN_ID) &&
    fields?.normal_stages?.type === "string" &&
    fields.hard_stages?.type === "string" &&
    fields.story_episodes?.type === "string" &&
    fields.simple_mode?.type === "boolean" &&
    fields.manual_boss?.type === "boolean"
  );
}

export function readAutoPushDraft(value: JsonValue): StageConfigDraft {
  const fields = jsonRecord(value);
  return {
    manual_boss: fields.manual_boss === true,
    explore_task_use_simple_mode: fields.simple_mode === true,
    explore_normal_task_list: typeof fields.normal_stages === "string" ? fields.normal_stages : "",
    explore_hard_task_list: typeof fields.hard_stages === "string" ? fields.hard_stages : "",
    main_story_regions: readMainStoryRegions(fields.story_episodes),
  };
}

export function patchAutoPushDraft(value: JsonValue, patch: Partial<StageConfigDraft>) {
  const next = { ...jsonRecord(value) };
  for (const field of Object.keys(AUTO_PUSH_FIELDS) as (keyof StageConfigDraft)[]) {
    const entry = patch[field];
    if (entry !== undefined) next[AUTO_PUSH_FIELDS[field]] = entry;
  }
  return next;
}

/** Empty legacy plans leave the plugin's existing defaults or saved plans intact. */
export function importProfileStageSettings(value: JsonValue, config: DynamicConfig | undefined) {
  if (!config) return value;
  return patchAutoPushDraft(value, {
    manual_boss: config.manual_boss,
    explore_task_use_simple_mode: config.explore_task_use_simple_mode,
    explore_normal_task_list:
      readMainStoryRegions(config.explore_normal_task_list).trim() || undefined,
    explore_hard_task_list: readMainStoryRegions(config.explore_hard_task_list).trim() || undefined,
    main_story_regions:
      config.main_story_regions === undefined
        ? undefined
        : readMainStoryRegions(config.main_story_regions),
  });
}

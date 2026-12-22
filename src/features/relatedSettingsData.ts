import type { TranslationKey } from "@/types/i18n";
import type { ConfigurationSection } from "@/shared/ConfigurationSections";

/** How a related config value is edited inline in the scheduler dialog. */
export type RelatedFieldKind = "text" | "int" | "float" | "bool";

export interface RelatedFieldOption {
  value: string;
  label: TranslationKey;
}

export type RelatedSettingItem =
  | { kind: "field"; key: string; label: TranslationKey; type: RelatedFieldKind }
  | { kind: "select"; key: string; label: TranslationKey; options: RelatedFieldOption[] }
  | { kind: "jump"; label: TranslationKey; section: ConfigurationSection }
  | { kind: "note"; label: TranslationKey };

const CAFE_CRITERIA: RelatedFieldOption[] = [
  { value: "lowest_affection", label: "cafe.lowestAffection" },
  { value: "highest_affection", label: "cafe.highestAffection" },
  { value: "starred", label: "cafe.starred" },
  { value: "name", label: "cafe.byName" },
];

/** Values accepted by the backend for `then` (kept in ConfigManager's order). */
const POST_ACTIONS: RelatedFieldOption[] = [
  { value: "无动作", label: "script.doNothing" },
  { value: "退出 Baas", label: "script.exitBaas" },
  { value: "退出 模拟器", label: "script.exitEmu" },
  { value: "退出 Baas 和 模拟器", label: "script.exitBoth" },
  { value: "关机", label: "script.shutdown" },
];

const TEAM_METHODS: RelatedFieldOption[] = [
  { value: "order", label: "team.order" },
  { value: "side", label: "team.side" },
  { value: "preset", label: "team.preset" },
];

const NONE: RelatedSettingItem[] = [{ kind: "note", label: "relatedSettings.none" }];

/**
 * Task -> related settings. Mirrors BAAS_ConfigManager's EVENT_LINKS table:
 * simple scalar settings are edited inline, complex ones (shop lists, crafting
 * priorities, lesson tables ...) link to their configuration section instead.
 */
export const RELATED_SETTINGS: Record<string, RelatedSettingItem[]> = {
  restart: [
    { kind: "field", key: "autostart", label: "script.autostart", type: "bool" },
    { kind: "select", key: "then", label: "script.then", options: POST_ACTIONS },
  ],
  arena: [
    { kind: "field", key: "ArenaLevelDiff", label: "arena.higherLevel", type: "int" },
    { kind: "field", key: "maxArenaRefreshTimes", label: "arena.maxRefreshTimes", type: "int" },
    { kind: "field", key: "ArenaComponentNumber", label: "relatedSettings.opponentSlot", type: "int" },
    { kind: "field", key: "ArenaStopFightWhenRank1", label: "arena.stopAtFirstPlace", type: "bool" },
    { kind: "field", key: "purchase_arena_ticket_times", label: "relatedSettings.arenaTicketTimes", type: "text" },
  ],
  cafe_reward: [
    { kind: "field", key: "cafe_reward_affection_pat_round", label: "cafe.patRounds", type: "int" },
    { kind: "field", key: "cafe_reward_collect_hour_reward", label: "relatedSettings.collectHourReward", type: "bool" },
    { kind: "field", key: "cafe_reward_has_no2_cafe", label: "cafe.hasNo2Cafe", type: "bool" },
    { kind: "field", key: "cafe_reward_interaction_shot_delay", label: "cafe.interactionShotDelay", type: "float" },
    { kind: "jump", label: "cafe.advancedSettings", section: "cafe" },
  ],
  no1_cafe_invite: [
    { kind: "select", key: "cafe_reward_invite1_criterion", label: "cafe.invite1Mode", options: CAFE_CRITERIA },
    { kind: "field", key: "cafe_reward_invite1_starred_student_position", label: "relatedSettings.invitePosition1", type: "int" },
    { kind: "field", key: "cafe_reward_use_invitation_ticket", label: "cafe.useInvitation", type: "bool" },
    { kind: "jump", label: "relatedSettings.cafeDetail", section: "cafe" },
  ],
  no2_cafe_invite: [
    { kind: "select", key: "cafe_reward_invite2_criterion", label: "cafe.invite2Mode", options: CAFE_CRITERIA },
    { kind: "field", key: "cafe_reward_invite2_starred_student_position", label: "relatedSettings.invitePosition2", type: "int" },
    { kind: "field", key: "cafe_reward_use_invitation_ticket", label: "cafe.useInvitation", type: "bool" },
    { kind: "jump", label: "relatedSettings.cafeDetail", section: "cafe" },
  ],
  lesson: [
    { kind: "field", key: "lesson_relationship_first", label: "lesson.relationshipFirst", type: "bool" },
    { kind: "field", key: "purchase_lesson_ticket_times", label: "sweep.purchaseLesson", type: "text" },
    { kind: "jump", label: "relatedSettings.lessonDetail", section: "schedule" },
  ],
  common_shop: [{ kind: "jump", label: "relatedSettings.shopCommon", section: "shop" }],
  tactical_challenge_shop: [{ kind: "jump", label: "relatedSettings.shopArena", section: "shop" }],
  rewarded_task: [
    { kind: "field", key: "rewarded_task_times", label: "sweep.rewarded", type: "text" },
    { kind: "field", key: "purchase_rewarded_task_ticket_times", label: "sweep.purchaseRewarded", type: "text" },
  ],
  normal_task: [
    { kind: "field", key: "mainlinePriority", label: "relatedSettings.normalPriority", type: "text" },
  ],
  hard_task: [
    { kind: "field", key: "hardPriority", label: "relatedSettings.hardPriority", type: "text" },
  ],
  scrimmage: [
    { kind: "field", key: "scrimmage_times", label: "sweep.scrimmage", type: "text" },
    { kind: "field", key: "purchase_scrimmage_ticket_times", label: "sweep.purchaseScrimmage", type: "text" },
  ],
  clear_special_task_power: [
    { kind: "field", key: "special_task_times", label: "sweep.special", type: "text" },
  ],
  create: [
    { kind: "field", key: "create_phase", label: "artifact.phaseCount", type: "int" },
    { kind: "jump", label: "relatedSettings.artifactDetail", section: "artifact" },
  ],
  total_assault: [
    { kind: "field", key: "totalForceFightDifficulty", label: "tactical.hardLevel", type: "text" },
  ],
  final_restriction_rls: [
    { kind: "jump", label: "relatedSettings.finalRlsDetail", section: "finalRestrictionRls" },
  ],
  activity_sweep: [
    { kind: "field", key: "activity_sweep_task_number", label: "sweep.activityNumber", type: "text" },
    { kind: "jump", label: "relatedSettings.activityDetail", section: "dailySweep" },
  ],
  dailyGameActivity: [
    { kind: "select", key: "choose_team_method", label: "team.chooseMethod", options: TEAM_METHODS },
    { kind: "jump", label: "relatedSettings.teamDetail", section: "team" },
  ],
  friend: [{ kind: "jump", label: "whitelist", section: "whitelist" }],
  joint_firing_drill: [{ kind: "jump", label: "relatedSettings.drillDetail", section: "drill" }],
  collect_daily_power: NONE,
  collect_daily_free_power: NONE,
  collect_reward: NONE,
  group: NONE,
  mail: NONE,
  momo_talk: NONE,
  pass: NONE,
};

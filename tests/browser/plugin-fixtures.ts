import type { JsonValue, PluginDescriptor } from "../../src/shared/Plugins";

const builtin = {
  schema_version: 1,
  api_version: 1,
  version: "1.0.0",
  source: "builtin",
  enabled: true,
  trusted: true,
  state: "available",
} as const;

export const pluginFixtures: PluginDescriptor[] = [
  {
    ...builtin,
    id: "baas.auto-push",
    name: { zh: "自动推图", en: "Auto push" },
    description: {
      zh: "执行普通、困难、剧情和活动，也可接管当前关卡或剧情。",
      en: "Run missions, stories and activities or continue from the current page.",
    },
    permissions: ["device.tasks"],
    settings_schema: {
      type: "object",
      properties: {
        normal_stages: { type: "string", default: "1", maxLength: 1000 },
        hard_stages: { type: "string", default: "1", maxLength: 1000 },
        story_episodes: { type: "string", default: "", maxLength: 500 },
        simple_mode: { type: "boolean", default: false },
        team_method: {
          type: "string",
          title: { zh: "编队来源", en: "Team source" },
          default: "profile",
          enum: ["profile", "side", "preset"],
        },
        team_plan: {
          type: "array",
          title: { zh: "按编队组指定属性", en: "Team attributes by formation group" },
          default: [],
          maxItems: 4,
          items: {
            type: "array",
            minItems: 1,
            maxItems: 5,
            items: { type: "string", enum: ["burst", "pierce", "mystic", "shock", "unused"] },
          },
        },
        manual_boss: { type: "boolean", default: false },
      },
    },
    actions: [
      ["normal", "推普通关卡", "Push normal missions"],
      ["hard", "推困难关卡", "Push hard missions"],
      ["story", "推主线剧情", "Push main story"],
      ["activity_mission", "推活动任务", "Push activity missions"],
      ["activity_story", "推活动剧情", "Push activity stories"],
      ["activity_challenge", "推活动挑战", "Push activity challenges"],
      ["current_stage", "接管当前关卡页", "Take over current stage page"],
      ["current_story", "接管当前剧情页", "Take over current story page"],
    ].map(([id, zh, en]) => ({
      id,
      name: { zh, en },
      execution: "host_automation",
      input_schema: {
        type: "object",
        properties:
          id === "normal" || id === "hard"
            ? { [`${id}_stages`]: { type: "string", minLength: 1, maxLength: 1000 } }
            : {},
      },
    })),
  },
  {
    ...builtin,
    id: "baas.hoard-ap",
    name: { zh: "囤体", en: "AP hoarding" },
    description: {
      zh: "设置目标时间并规划体力来源。",
      en: "Pick a target time and plan AP sources.",
    },
    permissions: ["compute", "device.tasks"],
    settings_schema: { type: "object" },
    actions: [
      {
        id: "plan",
        name: { zh: "生成计划", en: "Generate plan" },
        execution: "host_automation",
        input_schema: {
          type: "object",
          properties: {
            target_at: {
              type: "string",
              format: "date-time",
              title: { zh: "目标时间", en: "Target time" },
            },
            start_ap: {
              type: "integer",
              title: { zh: "当前体力", en: "Current AP" },
              default: 120,
            },
          },
        },
      },
    ],
  },
  {
    ...builtin,
    id: "baas.equipment-planner",
    name: { zh: "装备刷图规划", en: "Equipment farming planner" },
    description: {
      zh: "按装备缺口规划关卡与扫荡次数。",
      en: "Plan equipment farming from missing items.",
    },
    permissions: ["compute"],
    settings_schema: { type: "object" },
    actions: [
      {
        id: "plan",
        name: { zh: "规划装备刷取", en: "Plan equipment farming" },
        execution: "compute",
        input_schema: {
          type: "object",
          properties: {
            needs: {
              type: "array",
              title: { zh: "装备需求", en: "Equipment targets" },
              default: [{ slot: "hat", tier: 5, quantity: 20 }],
              items: {
                type: "object",
                properties: {
                  slot: {
                    type: "string",
                    title: { zh: "装备", en: "Equipment" },
                    enum: ["hat", "gloves", "shoes"],
                  },
                  tier: {
                    type: "integer",
                    title: { zh: "等级", en: "Tier" },
                    minimum: 1,
                    maximum: 10,
                  },
                  quantity: { type: "integer", title: { zh: "数量", en: "Quantity" }, minimum: 1 },
                },
              },
            },
          },
        },
      },
    ],
  },
  {
    ...builtin,
    id: "baas.inventory-calculator",
    name: { zh: "库存管理计算器", en: "Schale inventory calculator" },
    description: {
      zh: "计算 9×5 搜索棋盘上的物品位置。",
      en: "Calculate item locations on a 9 × 5 board.",
    },
    permissions: ["compute"],
    settings_schema: { type: "object" },
    actions: [
      {
        id: "solve",
        name: { zh: "计算棋盘概率", en: "Calculate board probabilities" },
        execution: "compute",
        input_schema: {
          type: "object",
          properties: {
            items: {
              type: "array",
              title: { zh: "备品规格", en: "Items" },
              minItems: 3,
              maxItems: 3,
              default: [
                { width: 2, height: 2, count: 1 },
                { width: 1, height: 2, count: 2 },
                { width: 1, height: 1, count: 0 },
              ],
              items: {
                type: "object",
                required: ["width", "height", "count"],
                properties: {
                  width: { type: "integer", title: { zh: "宽", en: "Width" }, minimum: 1 },
                  height: { type: "integer", title: { zh: "高", en: "Height" }, minimum: 1 },
                  count: { type: "integer", title: { zh: "数量", en: "Count" }, minimum: 0 },
                },
              },
            },
            empty_cells: { type: "array", items: { type: "integer" }, default: [] },
            placed: { type: "array", items: { type: "object" }, default: [] },
          },
        },
      },
    ],
  },
  {
    ...builtin,
    id: "baas.home-editor",
    name: { zh: "主页编辑", en: "Edit Home" },
    description: {
      zh: "设置主页区块的显示与排列顺序。",
      en: "Set visibility and order of Home sections.",
    },
    permissions: [],
    settings_schema: {
      type: "object",
      properties: {
        assets_visible: { type: "boolean", default: true },
        tasks_visible: { type: "boolean", default: true },
        shortcuts_visible: { type: "boolean", default: true },
        show_edit_entry: { type: "boolean", default: true },
        section_order: {
          type: "array",
          items: { type: "string", enum: ["shortcuts", "assets", "tasks", "logs"] },
          default: ["shortcuts", "assets", "tasks", "logs"],
        },
      },
    },
    actions: [],
  },
];

export const savedAutoPushValues: Record<string, JsonValue> = {
  normal_stages: "14-2",
  hard_stages: "16-3",
  story_episodes: "2,3",
  simple_mode: true,
  manual_boss: false,
  team_method: "profile",
  team_plan: [
    ["burst", "pierce"],
    ["mystic", "shock"],
  ],
};

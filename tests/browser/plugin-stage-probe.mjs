/* global window, document, CustomEvent, innerWidth */
import assert from "node:assert/strict";

const { chromium } = await import(process.env.PLAYWRIGHT_MODULE || "playwright");
const origin = process.env.FIXTURE_ORIGIN || "http://127.0.0.1:8318";
const url = `${origin}/tests/browser/workspace.html?pluginPreview=1&activity=1&section=general&saveDelay=550&toggleDelay=550`;
const browser = await chromium.launch({ headless: true });
const page = await browser.newPage({ viewport: { width: 1500, height: 960 } });
page.setDefaultTimeout(15000);
const errors = [];
page.on("pageerror", (error) => errors.push(error.message));
const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const stage = page.locator('[data-plugin-detail="baas.auto-push"]');
const artwork = page.locator('[data-plugin-detail="baas.restore-artwork"]');
const normal = button("执行: 普通关卡", stage);
const episodes = stage.getByRole("textbox", { name: "主线章节编号列表" });
const selectPlugin = (name) => button(name, page.locator("[data-plugin-list-scroll]")).click();
const waitForChecked = (locator, checked) =>
  locator.and(page.locator(`[aria-checked="${checked}"]`)).waitFor();
const commands = () =>
  page.evaluate(() => {
    let commands;
    window.dispatchEvent(
      new CustomEvent("fixture:plugin-commands", {
        detail: (value) => {
          commands = value;
        },
      })
    );
    return commands;
  });

try {
  await page.goto(url);
  await episodes.waitFor({ timeout: 30000 });
  assert.equal(await episodes.inputValue(), "3,1");
  const pluginSidebar = page.locator("#desktop-profile-pane [data-plugin-sidebar]");
  assert(await pluginSidebar.getByRole("searchbox", { name: "搜索插件" }).isVisible());
  const profileNavigation = page.locator("#desktop-profile-pane .profile-navigation");
  const profileRect = await profileNavigation.boundingBox();
  const pluginsRect = await pluginSidebar.boundingBox();
  assert(pluginsRect.y >= profileRect.y + profileRect.height);
  assert.equal(await page.locator("[data-plugin-workspace] [data-plugin-list-scroll]").count(), 0);
  const homeEntry = button("主页编辑", pluginSidebar);
  const homeSwitch = pluginSidebar.getByRole("switch", { name: "主页编辑", exact: true });
  const homeEntryRect = await homeEntry.boundingBox();
  const homeSwitchRect = await homeSwitch.boundingBox();
  assert(homeSwitchRect.x >= homeEntryRect.x + homeEntryRect.width - 1);
  assert.equal(homeSwitchRect.y, homeEntryRect.y);
  assert.equal(await page.getByRole("switch", { name: "主页编辑", exact: true }).count(), 1);
  assert.equal(
    await stage
      .locator("header")
      .first()
      .getByRole("button", { name: /^(启用|禁用)$/ })
      .count(),
    0
  );
  await homeSwitch.click();
  await homeSwitch.and(page.locator('[aria-disabled="true"]')).waitFor();
  assert.equal(await homeSwitch.getAttribute("aria-checked"), "true");
  await homeSwitch.press("Space");
  await waitForChecked(homeSwitch, false);
  assert(await episodes.isVisible());
  assert.equal(await homeEntry.getAttribute("aria-current"), null);
  assert.deepEqual(
    (await commands()).filter(({ command }) => command === "set_plugin_enabled"),
    [
      {
        command: "set_plugin_enabled",
        configId: "alpha",
        payload: { plugin_id: "baas.home-editor", enabled: false },
      },
    ]
  );
  await homeSwitch.press("Space");
  await waitForChecked(homeSwitch, true);
  const stageSwitch = pluginSidebar.getByRole("switch", { name: "自动推图", exact: true });
  await stageSwitch.click();
  await waitForChecked(stageSwitch, false);
  assert(await normal.isDisabled());
  assert(await button("活动剧情回顾", stage).isDisabled());
  await stageSwitch.click();
  await waitForChecked(stageSwitch, true);
  console.log("PASS right-aligned sidebar switches work independently of plugin selection");

  assert.equal(await button("保存配置", stage).count(), 0);
  assert.equal(await button("重新加载设置", stage).count(), 0);
  assert(await stage.getByText("第 10 章", { exact: true }).first().isVisible());
  assert.equal(
    (await commands()).filter(({ command }) => command === "update_plugin_settings").length,
    0
  );
  assert(await normal.isEnabled());
  await episodes.fill("2,2");
  assert.equal(await normal.isEnabled(), false);
  await page.waitForTimeout(350);
  assert.equal(
    (await commands()).filter(({ command }) => command === "update_plugin_settings").length,
    0
  );
  await episodes.fill("2, 1");
  await stage.getByText("设置已保存。", { exact: true }).waitFor();
  const update = (await commands()).find(({ command }) => command === "update_plugin_settings");
  assert.equal(update.configId, "alpha");
  assert.equal(update.payload.revision, 0);
  assert.equal(update.payload.values.normal_stages, "10-1");
  assert.equal(update.payload.values.story_episodes, "2,1");
  assert.equal((await commands()).filter(({ command }) => command === "solve").length, 0);
  await episodes.fill("4,1");
  await normal.click();
  await stage.locator('[data-plugin-job="succeeded"]').waitFor();
  const history = await commands();
  const lastUpdate = history.filter(({ command }) => command === "update_plugin_settings").at(-1);
  assert.equal(lastUpdate.payload.revision, 1);
  assert.equal(lastUpdate.payload.values.story_episodes, "4,1");
  const submitted = history.find(({ command }) => command === "run_plugin_action");
  assert(
    history.findIndex(
      ({ command, payload }) => command === "plugin_settings_saved" && payload === 2
    ) < history.indexOf(submitted)
  );
  assert(
    history.some(({ command, payload }) => command === "plugin_settings_saved" && payload === 2)
  );
  assert.equal(submitted.configId, "alpha");
  assert.equal(submitted.payload.action_id, "normal");
  assert.deepEqual(submitted.payload.input, { normal_stages: "10-1" });
  assert.equal(await button("执行操作", stage).count(), 0);
  await stage.getByRole("tab", { name: "活动关卡" }).click();
  assert(await stage.getByText("示例活动", { exact: true }).isVisible());
  await button("剧情", stage).click();
  await stage.locator('[data-plugin-job="succeeded"]').getByText("推活动剧情").waitFor();
  assert.equal(
    (await commands()).filter(({ command }) => command === "run_plugin_action").at(-1).payload
      .action_id,
    "activity_story"
  );
  console.log(
    "PASS sidebar under profiles, automatic revisioned saves and execution after acknowledgement"
  );

  await page.goto(url + "&failAction=current_stage");
  await button("接管当前关卡页", stage).click();
  const failedJob = stage.locator('[data-plugin-job="failed"]');
  await failedJob.getByText("The host device task did not complete successfully.").waitFor();
  const eventMission = button("推活动任务", stage);
  await eventMission.waitFor();
  const runs = async () =>
    (await commands()).filter(({ command }) => command === "run_plugin_action");
  assert.deepEqual(
    (await runs()).map(({ payload }) => payload.action_id),
    ["current_stage"]
  );
  assert.deepEqual((await runs())[0].payload.input, {});
  await episodes.fill("2,2");
  assert(await eventMission.isDisabled());
  await episodes.fill("2,1");
  await eventMission.click();
  await stage.locator('[data-plugin-job="succeeded"]').getByText("推活动任务").waitFor();
  const requests = await runs();
  assert.equal(requests.length, 2);
  const [takeover, mission] = requests;
  assert.equal(mission.configId, takeover.configId);
  assert.equal(mission.payload.action_id, "activity_mission");
  assert.deepEqual(mission.payload.input, {});
  assert.notEqual(mission.payload.request_id, takeover.payload.request_id);
  assert.equal(await eventMission.count(), 0);
  await page.goto(url + "&failAction=current_story");
  await button("接管当前剧情页", stage).click();
  await failedJob.waitFor();
  assert.equal(await eventMission.count(), 0);
  console.log("PASS event missions require explicit selection after a failed stage takeover");

  await page.goto(url + "&legacyStageInput=1&savedPlugin=1");
  await normal.click();
  await stage.locator('[data-plugin-job="succeeded"]').waitFor();
  assert.deepEqual(
    (await commands()).find(({ command }) => command === "run_plugin_action").payload.input,
    {}
  );
  await button("活动剧情回顾", stage).click();
  await page.locator('[data-page="home"][aria-hidden="false"]').waitFor();
  assert.deepEqual((await commands()).find(({ command }) => command === "solve").payload, {
    task: "start_event_recap_story",
  });
  console.log("PASS legacy action inputs and Event Recap remain available");

  await page.goto(url + "&savedPlugin=1");
  await episodes.waitFor();
  assert.equal(await episodes.inputValue(), "2,3");
  assert(await stage.getByText("第 14 章", { exact: true }).isVisible());
  await button("执行: 困难关卡", stage).click();
  await stage.locator('[data-plugin-job="succeeded"]').waitFor();
  assert.deepEqual(
    (await commands()).find(({ command }) => command === "run_plugin_action").payload.input,
    { hard_stages: "16-3" }
  );
  await button("导入配置档的推图设置", stage).click();
  assert.equal(await episodes.inputValue(), "3,1");
  await stage.getByText("设置已保存。", { exact: true }).waitFor();
  await selectPlugin("主页编辑");
  await selectPlugin("自动推图");
  await episodes.waitFor();
  assert.equal(await episodes.inputValue(), "3,1");
  await episodes.fill("4,3");
  await selectPlugin("主页编辑");
  await selectPlugin("自动推图");
  await episodes.waitFor();
  assert.equal(await episodes.inputValue(), "4,3");
  console.log("PASS saved plugin values take precedence and edits flush when switching plugins");

  const chooseTeam = async (name) => {
    await stage.getByRole("combobox", { name: "编队来源" }).click();
    await page.getByRole("option", { name, exact: true }).click();
  };
  const slots = stage.getByRole("combobox", { name: /号位/ });
  assert.equal(await slots.count(), 0);
  await chooseTeam("预设编队");
  assert.equal(await slots.count(), 20);
  const slot = stage.getByRole("combobox", { name: "第 2 组 · 5 号位", exact: true });
  await slot.click();
  await page.getByRole("option", { name: "爆发", exact: true }).click();
  await stage.getByText("设置已保存。", { exact: true }).waitFor();
  await chooseTeam("使用配置中的编队");
  assert.equal(await slots.count(), 0);
  await stage.getByText("设置已保存。", { exact: true }).waitFor();
  const savedTeam = (await commands())
    .filter(({ command }) => command === "update_plugin_settings")
    .at(-1).payload.values;
  assert.equal(savedTeam.team_method, "profile");
  assert.deepEqual(savedTeam.team_plan, [
    ["burst", "pierce"],
    ["mystic", "shock", "unused", "unused", "burst"],
  ]);
  await chooseTeam("按攻击属性编队");
  assert.equal(await slots.count(), 4);
  await button("仅保留侧栏位置", stage).click();
  await stage.getByText("设置已保存。", { exact: true }).waitFor();
  assert.deepEqual(
    (await commands()).filter(({ command }) => command === "update_plugin_settings").at(-1).payload
      .values.team_plan,
    [["burst", "pierce"]]
  );
  console.log(
    "PASS compact team controls preserve saved attributes and enforce the side slots on request"
  );

  await selectPlugin("装备刷图规划");
  const equipment = page.locator('[data-plugin-detail="baas.equipment-planner"]');
  const entry = equipment.getByRole("group", { name: "第 1 项", exact: true });
  await entry.waitFor();
  const equipmentSlot = await entry.getByRole("combobox").boundingBox();
  const equipmentTier = await entry.getByRole("spinbutton", { name: /等级/ }).boundingBox();
  assert.equal(equipmentSlot.y, equipmentTier.y);
  await button("添加装备", equipment).click();
  const secondTarget = equipment.getByRole("group", { name: "第 2 项", exact: true });
  await secondTarget.getByRole("spinbutton", { name: /数量/ }).fill("7");
  await equipment.getByRole("button", { name: "删除第 2 项", exact: true }).click();
  assert.equal(await secondTarget.count(), 0);

  await selectPlugin("库存管理计算器");
  const inventory = page.locator('[data-plugin-detail="baas.inventory-calculator"]');
  const itemB = inventory.getByRole("group", { name: "B", exact: true });
  await itemB.waitFor();
  assert.equal(
    await inventory
      .locator(".plugin-records")
      .getByRole("button", { name: /^(删除第|添加一项)/ })
      .count(),
    0
  );
  const boardCell = inventory
    .getByRole("group", { name: /9.*5|5.*9/ })
    .getByRole("button")
    .first();
  await boardCell.click();
  assert.equal(await boardCell.getAttribute("aria-pressed"), "true");
  await itemB.getByRole("spinbutton", { name: "B · 宽" }).fill("3");
  assert.equal(await boardCell.getAttribute("aria-pressed"), "false");
  console.log("PASS equipment and inventory use compact records with working inputs");

  await selectPlugin("主页编辑");
  const home = page.locator('[data-plugin-detail="baas.home-editor"]');
  const source = home.locator('[data-home-layout-section="shortcuts"]');
  const grip = source.locator("[data-home-layout-handle]");
  const target = home.locator('[data-home-layout-section="assets"]');
  await grip.scrollIntoViewIfNeeded();
  const gripBox = await grip.boundingBox();
  const sourceBox = await source.boundingBox();
  const targetBox = await target.boundingBox();
  await page.mouse.move(gripBox.x + gripBox.width / 2, gripBox.y + gripBox.height / 2);
  await page.mouse.down();
  await page.mouse.move(
    gripBox.x + gripBox.width / 2,
    gripBox.y + gripBox.height / 2 + targetBox.y - sourceBox.y,
    {
      steps: 16,
    }
  );
  assert.equal(await page.getByText("松开以导入配置压缩包").count(), 0);
  await page.mouse.up();
  await page.waitForFunction(
    () =>
      document
        .querySelector("[data-home-layout-section]")
        ?.getAttribute("data-home-layout-section") === "assets"
  );
  assert.equal(await page.getByText("松开以导入配置压缩包").count(), 0);
  assert(!(await commands()).some(({ command }) => command === "import_config"));
  await button("保存配置", home).click();
  await home.getByText("设置已保存。", { exact: true }).waitFor();
  assert.deepEqual(
    (await commands()).filter(({ command }) => command === "update_plugin_settings").at(-1).payload
      .values.section_order,
    ["assets", "shortcuts", "tasks", "logs"]
  );
  console.log("PASS pointer drag reorders home sections without starting archive import");

  await selectPlugin("反和谐");
  await artwork.getByText("恢复国服原始立绘", { exact: true }).waitFor();
  await button("执行", artwork).click();
  await page.locator('[data-page="home"][aria-hidden="false"]').waitFor();
  assert.deepEqual(
    (await commands()).filter(({ command }) => command === "solve"),
    [{ command: "solve", configId: "alpha", payload: { task: "start_fhx" } }]
  );
  console.log("PASS the artwork plugin dispatches the existing one-shot command");

  await button("配置").click();
  const configuration = page.locator('[data-page="configuration"][aria-hidden="false"]');
  await configuration.getByRole("heading", { name: "咖啡厅", exact: true }).waitFor();
  const navigation = page.locator(".configuration-navigation");
  assert.equal(await button("推图", navigation).count(), 0);
  assert.equal(await button("其他", navigation).count(), 0);
  const patStyle = configuration.getByRole("region", { name: "摸头风格" });
  const advanced = patStyle.locator("summary");
  await advanced.click();
  const settingsLabel = patStyle.locator(".settings-label").first();
  assert.equal((await advanced.boundingBox()).x, (await settingsLabel.boundingBox()).x);
  assert(await patStyle.locator("details[open] input").isVisible());
  await button("偏好").click();
  const reload = button("重载界面");
  await reload.waitFor();
  assert.equal((await reload.boundingBox()).height, 32);
  console.log("PASS removed configuration entries, flush disclosure alignment, 32px reload button");

  await page.goto(url + "&untrustedPlugin=1");
  await waitForChecked(homeSwitch, false);
  const trust = page.getByRole("dialog", { name: "信任此插件？", exact: true });
  await homeSwitch.click();
  await trust.waitFor();
  await button("取消", trust).click();
  await trust.waitFor({ state: "hidden" });
  assert.equal(
    (await commands()).filter(({ command }) => command === "set_plugin_enabled").length,
    0
  );
  await homeSwitch.click();
  await button("信任并启用", trust).click();
  await trust.waitFor({ state: "hidden" });
  await waitForChecked(homeSwitch, true);
  assert(await episodes.isVisible());
  assert.deepEqual(
    (await commands()).find(({ command }) => command === "set_plugin_enabled").payload,
    { plugin_id: "baas.home-editor", enabled: true, trust_code: true }
  );
  await selectPlugin("主页编辑");
  await button("卸载", home).click();
  const uninstall = page.getByRole("dialog", { name: "卸载", exact: true });
  await button("卸载", uninstall).click();
  await homeSwitch.waitFor({ state: "hidden" });
  assert.deepEqual(
    (await commands()).find(({ command }) => command === "uninstall_plugin").payload,
    { plugin_id: "baas.home-editor" }
  );
  console.log("PASS external switches require trust and the uninstall confirmation still works");

  const appearance = page.locator('[data-plugin-detail="client:legacy-ui"]');
  const packRequests = [];
  page.on("request", (request) => {
    if (request.url().includes("/plugins/baas-legacy-ui-")) packRequests.push(request.url());
  });
  await selectPlugin("BA 风格外观");
  await button("安装", appearance).waitFor();
  assert.equal(packRequests.length, 0);
  assert.equal(await pluginSidebar.getByRole("switch", { name: "BA 风格外观" }).count(), 0);
  const accent = () => page.evaluate(() => document.documentElement.style.getPropertyValue("--primary"));
  const originalAccent = await accent();
  await button("安装", appearance).click();
  const enable = appearance.getByRole("switch", { name: "启用 BA 风格" });
  await waitForChecked(enable, false);
  assert.equal(packRequests.length, 1);
  assert.equal(await accent(), originalAccent);
  await enable.click();
  await waitForChecked(enable, true);
  await page.waitForFunction(() => document.documentElement.style.getPropertyValue("--primary") === "#128afa");
  await button("偏好").click();
  await button("外观").click();
  const styleSwitch = page.getByRole("switch", { name: "启用 BA 风格", exact: true });
  await waitForChecked(styleSwitch, true);
  await styleSwitch.click();
  await waitForChecked(styleSwitch, false);
  assert.equal(await accent(), originalAccent);
  await styleSwitch.click();
  await waitForChecked(styleSwitch, true);
  assert.equal(await accent(), "#128afa");
  await button("插件设置").click();
  await waitForChecked(enable, true);
  await button("卸载", appearance).click();
  await button("卸载", uninstall).click();
  await button("安装", appearance).waitFor();
  assert.equal(await accent(), originalAccent);
  assert.equal(await page.evaluate(() => window.localStorage.getItem("client:legacy-ui")), null);
  assert(!(await commands()).some(({ command, payload }) =>
    command === "install_plugin" || payload?.plugin_id === "client:legacy-ui"
  ));
  console.log("PASS opt-in appearance install, enable and removal stay on the client");

  await page.setViewportSize({ width: 393, height: 852 });
  await page.goto(url);
  const pluginPicker = page.getByRole("combobox", { name: "插件目录" });
  const compactSwitch = page.getByRole("switch", { name: "自动推图", exact: true });
  await compactSwitch.waitFor();
  assert((await compactSwitch.boundingBox()).x > (await pluginPicker.boundingBox()).x);
  await compactSwitch.click();
  await waitForChecked(compactSwitch, false);
  assert(await normal.isDisabled());
  await pluginPicker.click();
  await page.getByRole("option", { name: "装备刷图规划" }).click();
  const narrowFields = equipment.locator(".plugin-records");
  const narrowTier = narrowFields.getByRole("spinbutton", { name: /等级/ });
  await narrowFields
    .locator(".plugin-record-label")
    .filter({ hasText: /^等级$/ })
    .waitFor();
  const fieldBox = await narrowTier.boundingBox();
  const editorBox = await narrowFields.boundingBox();
  assert(fieldBox.width > 40);
  assert(fieldBox.x + fieldBox.width <= editorBox.x + editorBox.width);
  await pluginPicker.click();
  await page.getByRole("option", { name: "库存管理计算器" }).click();
  const narrowWidth = inventory.getByRole("spinbutton", { name: "C · 宽" });
  await narrowWidth.waitFor();
  assert((await narrowWidth.boundingBox()).width > 40);
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  console.log("PASS narrow equipment and inventory have visible labels and usable columns");

  await page.goto(url + "&legacyPlugins=1");
  await stage.getByRole("switch", { name: "手动首领战" }).waitFor();
  assert.equal(await compactSwitch.count(), 0);
  assert(await normal.isEnabled());
  const picker = page.getByRole("combobox", { name: "插件目录" });
  await picker.click();
  await page.getByRole("option", { name: "反和谐" }).click();
  await artwork.getByRole("heading", { name: "反和谐", exact: true }).waitFor();
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  assert.deepEqual(errors, []);
  console.log("PASS older backend fallback, narrow plugin selector and no page errors");
} finally {
  await browser.close();
}

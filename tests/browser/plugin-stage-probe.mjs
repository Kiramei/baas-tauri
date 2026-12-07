/* global window, document, CustomEvent, innerWidth */
import assert from "node:assert/strict";

const { chromium } = await import(process.env.PLAYWRIGHT_MODULE || "playwright");
const origin = process.env.FIXTURE_ORIGIN || "http://127.0.0.1:8318";
const url = `${origin}/tests/browser/workspace.html?pluginPreview=1&activity=1&section=general&saveDelay=550`;
const browser = await chromium.launch({ headless: true });
const page = await browser.newPage({ viewport: { width: 1500, height: 960 } });
const errors = [];
page.on("pageerror", (error) => errors.push(error.message));
const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const stage = page.locator('[data-plugin-detail="baas.auto-push"]');
const artwork = page.locator('[data-plugin-detail="baas.restore-artwork"]');
const normal = button("执行: 普通关卡", stage);
const episodes = stage.getByRole("textbox", { name: "主线章节编号列表" });
const selectPlugin = (name) => button(name, page.locator("[data-plugin-list-scroll]")).click();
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
  assert.equal(await button("保存配置", stage).count(), 0);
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
  await stage.getByRole("tab", { name: "活动关卡" }).click();
  assert(await stage.getByText("示例活动", { exact: true }).isVisible());
  await button("剧情", stage).click();
  assert.equal(
    (await commands()).filter(({ command }) => command === "run_plugin_action").at(-1).payload
      .action_id,
    "activity_story"
  );
  console.log(
    "PASS sidebar under profiles, automatic revisioned saves and execution after acknowledgement"
  );

  await page.goto(url + "&savedPlugin=1");
  await episodes.waitFor();
  assert.equal(await episodes.inputValue(), "2,3");
  assert(await stage.getByText("第 14 章", { exact: true }).isVisible());
  await button("导入配置档的推图设置", stage).click();
  assert.equal(await episodes.inputValue(), "3,1");
  await stage.getByText("设置已保存。", { exact: true }).waitFor();
  await button("重新加载设置", stage).click();
  await episodes.waitFor();
  assert.equal(await episodes.inputValue(), "3,1");
  await episodes.fill("4,3");
  await selectPlugin("主页编辑");
  await selectPlugin("自动推图");
  await episodes.waitFor();
  assert.equal(await episodes.inputValue(), "4,3");
  console.log("PASS saved plugin values take precedence and edits flush when switching plugins");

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

  await page.setViewportSize({ width: 393, height: 852 });
  await page.goto(url + "&legacyPlugins=1");
  await stage.getByRole("switch", { name: "手动首领战" }).waitFor();
  assert(await normal.isEnabled());
  const picker = page.getByRole("combobox", { name: "已安装插件" });
  await picker.click();
  await page.getByRole("option", { name: "反和谐" }).click();
  await artwork.getByRole("heading", { name: "反和谐", exact: true }).waitFor();
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  assert.deepEqual(errors, []);
  console.log("PASS older backend fallback, narrow plugin selector and no page errors");
} finally {
  await browser.close();
}

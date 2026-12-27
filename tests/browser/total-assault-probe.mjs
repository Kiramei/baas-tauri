// Run against the WebUI or Android Vite workspace with Playwright.
/* global document, window, CustomEvent */
import assert from "node:assert/strict";

const { chromium } = await import(process.env.PLAYWRIGHT_MODULE || "playwright");
const origin = process.env.FIXTURE_ORIGIN || "http://127.0.0.1:8192";
const browser = await chromium.launch({ channel: process.env.PLAYWRIGHT_CHANNEL });

try {
  const page = await browser.newPage({
    viewport: process.env.MOBILE ? { width: 412, height: 900 } : { width: 1280, height: 960 },
    timezoneId: "Asia/Tokyo",
  });
  await page.goto(`${origin}/tests/browser/workspace.html?configuration=1&lang=zh`, {
    timeout: 90_000,
  });
  const open = async (profile) => {
    const search = page.locator("[data-configuration-search]:visible").first();
    await search.fill("总力战 保留挑战券");
    await search.press("Enter");
    const editor = page.locator(
      `[data-profile-id="${profile}"] [data-configuration-section="tactical"]`
    );
    await editor.waitFor();
    await search.fill("");
    return editor;
  };
  const select = async (editor, name, value) => {
    await editor.getByRole("combobox", { name, exact: true }).click();
    await page.getByRole("option", { name: value, exact: true }).click();
  };
  const saved = (profile, key, value) =>
    page.waitForFunction(
      ([profile, key, value]) =>
        JSON.parse(document.querySelector("[data-fixture-config-state]").textContent)[profile][
          key
        ] === value,
      [profile, key, value]
    );
  const editor = await open("alpha");
  const season = editor.getByRole("status");
  const count = editor.getByRole("spinbutton", { name: "保留挑战券" });
  assert.match(await season.innerText(), /进行中/);
  assert.match(await season.locator("time").first().innerText(), /12:00/);
  assert.equal(await season.locator("time").count(), 3);
  assert.equal(await editor.getByRole("combobox").count(), 1);
  assert.equal(await editor.getByRole("switch").count(), 2);
  assert.equal(await count.count(), 0);

  await select(editor, "运行模式", "全自动");
  assert.equal(await editor.getByRole("combobox").count(), 3);
  assert.equal(await count.count(), 0);
  await select(editor, "自动通关难度", "Extreme");
  await select(editor, "未完成的战斗", "放弃并继续");
  await saved("alpha", "totalForceFightUnfinishedAction", "cancel");
  await select(editor, "运行模式", "高难手动");
  assert.equal(await editor.getByRole("combobox").count(), 4);
  assert.equal(await count.inputValue(), "3");
  await select(editor, "手动目标难度", "Hard");
  await editor.getByText(/将按全自动执行/).waitFor();
  await select(editor, "手动目标难度", "Insane");
  await count.fill("-8");
  await saved("alpha", "totalForceFightReserveTickets", -1);
  assert.equal(await count.inputValue(), "-1");
  await count.fill("1.5");
  assert.equal(await count.getAttribute("aria-invalid"), "true");

  await page.evaluate(() =>
    window.dispatchEvent(
      new CustomEvent("fixture:total-assault", {
        detail: { open: "off_season", next_open_time: 1_800_000_000, rank_reward_claim_time: -1 },
      })
    )
  );
  await season.getByText("休赛期").waitFor();
  assert.equal(await season.locator("time").count(), 1);
  assert.equal(
    await season.locator("time").getAttribute("datetime"),
    new Date(1_800_000_000_000).toISOString()
  );
  assert.equal(await count.inputValue(), "1.5");
  await select(editor, "运行模式", "纯手动");
  await saved("alpha", "totalForceFightMode", "manual_only");
  await editor.getByRole("switch", { name: "赛季排名奖励" }).click();
  await saved("alpha", "totalForceFightCollectSeasonReward", false);
  const state = async () =>
    JSON.parse(await page.locator("[data-fixture-config-state]").textContent());
  const { alpha } = await state();
  assert.equal(alpha.totalForceFightReserveTickets, -1);
  assert.equal(alpha.totalForceFightDifficulty, "EXTREME");
  assert.equal(alpha.totalForceFightCollectAccumulatedReward, true);
  assert.equal(alpha.total_assault.open, "off_season");

  await page.getByText("Global · Preview", { exact: true }).first().click();
  const legacy = await open("beta");
  await legacy.getByText("未记录", { exact: true }).waitFor();
  assert(await legacy.getByRole("combobox", { name: "运行模式" }).isDisabled());
  assert.equal(await legacy.locator('[role="switch"]:disabled').count(), 2);
  await select(legacy, "自动通关难度", "VeryHard");
  await saved("beta", "totalForceFightDifficulty", "VERYHARD");
  assert.deepEqual(
    Object.keys((await state()).beta).filter((key) => key.startsWith("totalForceFight")),
    ["totalForceFightDifficulty"]
  );
} finally {
  await browser.close();
}

// Run against the Android Vite workspace with Playwright.
/* global document */
import assert from "node:assert/strict";

const { chromium } = await import(process.env.PLAYWRIGHT_MODULE || "playwright");
const origin = process.env.FIXTURE_ORIGIN || "http://127.0.0.1:8191";
const browser = await chromium.launch({ channel: process.env.PLAYWRIGHT_CHANNEL });

try {
  const page = await browser.newPage({ viewport: { width: 412, height: 900 } });
  await page.goto(`${origin}/tests/browser/workspace.html?configuration=1&lang=zh`, {
    timeout: 90_000,
  });
  const open = async (profile) => {
    const search = page.locator("[data-configuration-search]:visible").first();
    await search.fill("截图间隔");
    await search.press("Enter");
    const editor = page.locator(
      `[data-profile-id="${profile}"] [data-configuration-section="script"]`
    );
    await editor.waitFor();
    await search.fill("");
    return editor.getByRole("combobox", { name: "国际服游戏语言", exact: true });
  };
  const saved = (value) =>
    page.waitForFunction(
      (expected) =>
        JSON.parse(document.querySelector("[data-fixture-config-state]").textContent).beta
          .android_global_ocr_language === expected,
      value
    );
  const state = async () =>
    JSON.parse(await page.locator("[data-fixture-config-state]").textContent());
  const cn = await open("alpha");
  assert.equal(await cn.count(), 0);
  await page.getByText("Global · Preview", { exact: true }).first().click();
  const language = await open("beta");
  const initial = await state();
  await language.click();
  assert.deepEqual(await page.getByRole("option").allTextContents(), [
    "自动检测",
    "繁體中文",
    "한국어",
    "English",
  ]);
  await page.getByRole("option", { name: "繁體中文" }).click();
  await saved("zh-tw");
  assert.deepEqual(await state(), {
    ...initial,
    beta: { ...initial.beta, android_global_ocr_language: "zh-tw" },
  });
  await page.getByRole("button", { name: "撤销", exact: true }).click();
  await saved("auto");
  await page.getByRole("button", { name: "重做", exact: true }).click();
  await saved("zh-tw");
} finally {
  await browser.close();
}

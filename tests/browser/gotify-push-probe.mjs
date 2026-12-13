// Run against the WebUI or Android Vite workspace. No backend or network push is required.
/* global document */
import assert from "node:assert/strict";

const { chromium } = await import(process.env.PLAYWRIGHT_MODULE || "playwright");
const origin = process.env.FIXTURE_ORIGIN || "http://127.0.0.1:8192";
const browser = await chromium.launch({ channel: process.env.PLAYWRIGHT_CHANNEL });

try {
  const page = await browser.newPage({
    viewport: process.env.MOBILE ? { width: 412, height: 900 } : { width: 1280, height: 800 },
  });
  await page.goto(`${origin}/tests/browser/workspace.html?configuration=1&lang=zh`, {
    timeout: 90_000,
  });
  await page.getByRole("button", { name: "配置", exact: true }).click();
  const openPush = async (profile) => {
    const search = page.locator("[data-configuration-search]:visible").first();
    await search.fill("Gotify");
    await search.press("Enter");
    const editor = page.locator(
      `[data-profile-id="${profile}"] [data-configuration-section="push"]`
    );
    await editor.waitFor();
    await search.fill("");
    return editor;
  };
  const current = await openPush("alpha");
  const url = current.getByLabel("Gotify 服务器地址", { exact: true });
  const token = current.getByLabel("Gotify 应用令牌", { exact: true });
  const hint = current.getByRole("status").filter({ hasText: "Gotify" });
  await url.fill("https://push.example.com/gotify/");
  await hint.waitFor();
  await token.fill("fixture-token");
  await hint.waitFor({ state: "hidden" });
  assert.equal(await token.getAttribute("type"), "password");
  const waitForToken = (value) =>
    page.waitForFunction(
      (value) =>
        JSON.parse(document.querySelector("[data-fixture-config-state]").textContent).alpha
          .push_gotify_token === value,
      value
    );
  await waitForToken("fixture-token");
  await current.getByRole("button", { name: "显示Gotify 应用令牌" }).click();
  assert.equal(await token.getAttribute("type"), "text");

  await page.getByText("Global · Preview", { exact: true }).first().click();
  await current.waitFor({ state: "hidden" });
  const legacy = await openPush("beta");
  assert(await legacy.getByLabel("Gotify 服务器地址", { exact: true }).isDisabled());
  assert(await legacy.getByLabel("Gotify 应用令牌", { exact: true }).isDisabled());
  const { beta } = JSON.parse(await page.locator("[data-fixture-config-state]").textContent());
  assert(!Object.hasOwn(beta, "push_gotify_token"));
  assert(!Object.hasOwn(beta, "push_gotify_url"));

  await page.getByText("Schale · 日常", { exact: true }).first().click();
  await current.waitFor();
  assert.equal(await token.getAttribute("type"), "password");
  assert.equal(await url.inputValue(), "https://push.example.com/gotify/");
  await token.fill("");
  await waitForToken("");
} finally {
  await browser.close();
}

import assert from "node:assert/strict";
import { mkdirSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";
import { createExportServer } from "./static-export-server.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: { channel: { type: "string", default: "msedge" } },
});
let server;
const base = positionals[0] || await (async () => {
  server = createExportServer(path.join(root, "docs/out"));
  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", resolve);
  });
  return `http://127.0.0.1:${server.address().port}`;
})();
const { chromium } = createRequire(import.meta.url)(process.env.PLAYWRIGHT_MODULE || "playwright");
const cache = path.join(root, ".cache/deployment/github-repositories");
mkdirSync(cache, { recursive: true });
const expectedUrls = [
  "https://github.com/pur1fying/blue_archive_auto_script",
  "https://github.com/Kiramei/baas-tauri",
];
let browser;
let cases = 0;
try {
  browser = await chromium.launch({
    ...(values.channel === "chromium" ? {} : { channel: values.channel }),
    headless: true,
  });
  for (const locale of ["en", "zh"]) for (const theme of ["light", "dark"]) for (const mobile of [false, true]) {
    const viewport = mobile ? { width: 320, height: 844 } : { width: 1440, height: 960 };
    const context = await browser.newContext({ viewport, hasTouch: mobile });
    await context.route("https://github.com/**", route => route.fulfill({ status: 200, contentType: "text/html", body: "<!doctype html><title>Repository</title>" }));
    await context.addInitScript(({ theme, locale }) => {
      localStorage.setItem("theme", theme);
      localStorage.setItem("baas-docs-locale", locale);
    }, { theme, locale });
    const page = await context.newPage();
    const pageErrors = [];
    page.on("pageerror", error => pageErrors.push(error.message));
    try {
      assert.equal((await page.goto(`${base}/docs/${locale}/guide/install/`)).status(), 200);
      await page.waitForFunction(dark => document.documentElement.classList.contains("dark") === dark, theme === "dark");
      const trigger = page.locator("button.baas-github-trigger").filter({ visible: true });
      await trigger.waitFor({ state: "visible" });
      assert.equal(await trigger.count(), 1, "Exactly one repository trigger should be visible");
      assert.equal(await trigger.getAttribute("aria-label"), locale === "zh" ? "GitHub 仓库" : "GitHub repositories");
      assert.equal(await trigger.getAttribute("aria-expanded"), "false");
      const menu = trigger.locator("..").locator(".baas-github-popover");
      if (mobile) await trigger.tap();
      else await trigger.hover();
      await menu.waitFor({ state: "visible" });
      assert.equal(await trigger.getAttribute("aria-expanded"), "true");
      const links = menu.locator("a");
      assert.equal(await links.count(), 2);
      assert.deepEqual(await links.evaluateAll(items => items.map(item => item.getAttribute("href"))), expectedUrls);
      for (const link of await links.all()) {
        assert.equal(await link.getAttribute("target"), "_blank");
        assert.ok((await link.getAttribute("rel"))?.split(/\s+/).includes("noopener"));
        assert.ok(await link.evaluate(element => element.scrollWidth <= element.clientWidth + 1), "Repository text must fit its row");
      }
      const bounds = await menu.boundingBox();
      assert.ok(bounds && bounds.width > 0 && bounds.height > 0, "Repository menu must have visible dimensions");
      assert.ok(bounds.x >= -1 && bounds.x + bounds.width <= viewport.width + 1, "Repository menu must fit the viewport horizontally");
      assert.ok(bounds.y >= -1 && bounds.y + bounds.height <= viewport.height + 1, "Repository menu must fit the viewport vertically");
      assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1), "Repository menu must not cause horizontal overflow");
      await page.screenshot({ path: path.join(cache, `${locale}-${theme}-${mobile ? "mobile" : "desktop"}.png`), animations: "disabled" });
      if (!mobile) {
        await links.first().hover();
        assert.equal(await trigger.getAttribute("aria-expanded"), "true", "Moving from trigger to a repository must keep the menu open");
        await page.mouse.move(0, viewport.height - 1);
        await menu.waitFor({ state: "hidden" });
        await trigger.hover();
        await menu.waitFor({ state: "visible" });
      } else {
        await trigger.tap();
        await menu.waitFor({ state: "hidden" });
        await trigger.tap();
        await menu.waitFor({ state: "visible" });
      }
      for (let index = 0; index < expectedUrls.length; index++) {
        const popupPromise = context.waitForEvent("page");
        if (mobile) await links.nth(index).tap();
        else await links.nth(index).click();
        const popup = await popupPromise;
        await popup.waitForLoadState("domcontentloaded");
        assert.equal(popup.url(), expectedUrls[index], "Activating a repository must open its GitHub page");
        await popup.close();
      }
      if (mobile) await page.touchscreen.tap(8, viewport.height - 8);
      else await page.mouse.click(8, viewport.height - 8);
      await menu.waitFor({ state: "hidden" });
      assert.equal(await trigger.getAttribute("aria-expanded"), "false");
      await trigger.focus();
      await page.keyboard.press("Enter");
      await menu.waitFor({ state: "visible" });
      await page.keyboard.press("Tab");
      assert.equal(await links.first().evaluate(element => document.activeElement === element), true);
      if (!mobile) await page.mouse.move(0, viewport.height - 1);
      assert.equal(await trigger.getAttribute("aria-expanded"), "true", "Pointer leaving must not hide keyboard-focused links");
      await page.keyboard.press("Escape");
      await menu.waitFor({ state: "hidden" });
      assert.equal(await trigger.getAttribute("aria-expanded"), "false");
      assert.equal(await trigger.evaluate(element => document.activeElement === element), true, "Escape should return focus to the trigger");
      await page.keyboard.press("Enter");
      await menu.waitFor({ state: "visible" });
      await page.keyboard.press("Tab");
      await page.keyboard.press("Tab");
      assert.equal(await links.last().evaluate(element => document.activeElement === element), true);
      await page.keyboard.press("Tab");
      await menu.waitFor({ state: "hidden" });
      assert.deepEqual(pageErrors, []);
      cases++;
    } finally {
      await context.close();
    }
  }
  console.log(JSON.stringify({ cases, failures: 0 }));
} finally {
  if (browser) await browser.close();
  if (server) await new Promise(resolve => { server.close(resolve); server.closeAllConnections(); });
}

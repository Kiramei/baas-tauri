import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { createExportServer } from "./static-export-server.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const { chromium } = createRequire(import.meta.url)(process.env.PLAYWRIGHT_MODULE || "playwright");
const server = createExportServer(path.join(root, "docs/out"), "");
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const base = `http://127.0.0.1:${server.address().port}`;
const browser = await chromium.launch({ headless: true });
const cache = path.join(root, ".cache/baasx-docs");
mkdirSync(cache, { recursive: true });
const cases = [],
  errors = [];
const routes = {
  quickstart: "",
  configuration: "configuration/",
  scheduler: "scheduler/",
  packs: "command-packs/",
};

try {
  for (const locale of ["zh", "en"])
    for (const theme of ["light", "dark"])
      for (const mobile of [false, true]) {
        if (process.argv.includes("--smoke") && (locale !== "zh" || theme !== "dark" || mobile))
          continue;
        const context = await browser.newContext({
          viewport: mobile ? { width: 390, height: 844 } : { width: 1440, height: 1100 },
          reducedMotion: "reduce",
        });
        await context.addInitScript((theme) => localStorage.setItem("theme", theme), theme);
        const page = await context.newPage();
        page.on("pageerror", (error) => errors.push(error.message));
        const text = (zh, en) => (locale === "zh" ? zh : en);
        await context.grantPermissions(["clipboard-read", "clipboard-write"], { origin: base });
        assert.equal((await page.goto(`${base}/docs/${locale}/baasx/installation/`)).status(), 200);
        const tabs = page.getByRole("tablist", {
          name: text("包管理器", "Package manager"),
          exact: true,
        });
        const install = tabs.locator("../..");
        const copy = install.getByRole("button", { name: text("复制命令", "Copy command"), exact: true });
        for (const [name, command] of [
          ["npm", "npm install -g baasx-cli"],
          ["pnpm", "pnpm add -g baasx-cli"],
          ["yarn", "yarn global add baasx-cli"],
          ["bun", "bun add -g baasx-cli"],
          ["cnpm", "cnpm install -g baasx-cli"],
          ["deno", "deno install -g -A --name baasx npm:baasx-cli"],
        ]) {
          const tab = tabs.getByRole("tab", { name, exact: true });
          await tab.click();
          assert.equal(await tab.getAttribute("aria-selected"), "true");
          const code = install.locator("pre code:visible");
          assert.equal(await code.innerText(), command);
          const inlineStyle = await code.evaluate((element) => {
            const style = getComputedStyle(element);
            return {
              borderWidth: style.borderWidth,
              borderRadius: style.borderRadius,
              background: style.backgroundColor,
            };
          });
          assert.deepEqual(inlineStyle, {
            borderWidth: "0px",
            borderRadius: "0px",
            background: "rgba(0, 0, 0, 0)",
          });
          await copy.click();
          assert.equal(await page.evaluate(() => navigator.clipboard.readText()), command);
          assert.equal(await install.getByRole("status").textContent(), text("已复制", "Copied"));
        }
        cases.push({ locale, theme, mobile, scenario: "package-manager-install", passed: true });
        for (const [scenario, route] of Object.entries(routes)) {
          assert.equal((await page.goto(`${base}/docs/${locale}/baasx/${route}`)).status(), 200);
          const src = `/media/baasx/${locale}/${scenario}.webp`;
          const image = page.locator(`img.baas-screenshot[src="${src}"]`);
          await image.scrollIntoViewIfNeeded();
          const alt = await image.getAttribute("alt");
          assert.ok(alt?.trim());
          assert.equal(await page.locator("[data-baasx-demo], .xterm").count(), 0);
          await image.evaluate(async (element) => {
            await element.decode();
            const rect = element.getBoundingClientRect();
            if (!element.naturalWidth || !rect.width || rect.left < 0 || rect.right > innerWidth + 1) {
              throw new Error(`Screenshot does not fit the viewport: ${element.src}`);
            }
          });
          await image.click();
          const preview = page.getByRole("dialog", { name: alt, exact: true });
          await preview.waitFor();
          assert.equal(new URL(await preview.locator("img").getAttribute("src"), base).pathname, src);
          await page.keyboard.press("Escape");
          await preview.waitFor({ state: "hidden" });
          cases.push({ locale, theme, mobile, scenario, passed: true });
        }
        await context.close();
      }
  assert.deepEqual(errors, []);
  writeFileSync(
    path.join(cache, "validation.json"),
    JSON.stringify({ cases, errors }, null, 2) + "\n"
  );
  console.log(JSON.stringify({ cases: cases.length, errors }));
} finally {
  await browser.close();
  await new Promise((resolve) => server.close(resolve));
}

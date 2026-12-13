// Run against the WebUI workspace fixture with synthetic profiles and no backend.
/* global document */
import assert from "node:assert/strict";

const { chromium } = await import(process.env.PLAYWRIGHT_MODULE || "playwright");
const origin = process.env.FIXTURE_ORIGIN || "http://127.0.0.1:8192";
const browser = await chromium.launch({ channel: process.env.PLAYWRIGHT_CHANNEL });

try {
  const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
  await page.goto(`${origin}/tests/browser/workspace.html?configuration=1&lang=zh&theme=dark`);
  const open = (name) => page.getByRole("button", { name, exact: true }).click();
  await open("配置");
  await open("制造");
  const count = page.getByRole("spinbutton", { name: "制造次数" });
  assert.equal(await count.getAttribute("max"), "999");
  for (const value of ["11", "99", "999"]) {
    await count.fill(value);
    assert.equal(await count.getAttribute("aria-invalid"), "false");
    await page.waitForFunction(
      (value) =>
        JSON.parse(document.querySelector("[data-fixture-config-state]").textContent).alpha
          .createTime === value,
      value
    );
  }
  await open("咖啡厅");
  await open("制造");
  assert.equal(await count.inputValue(), "999");

  for (const value of ["1000", "0", "1.5", ""]) {
    await count.fill(value);
    if (value) assert.equal(await count.getAttribute("aria-invalid"), "true");
    // Leaving the editor flushes pending writes, including drafts still within the debounce period.
    await open("咖啡厅");
    const saved = JSON.parse(await page.locator("[data-fixture-config-state]").textContent());
    assert.equal(saved.alpha.createTime, "999");
    await open("制造");
  }
} finally {
  await browser.close();
}

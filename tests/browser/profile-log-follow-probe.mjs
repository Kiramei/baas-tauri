// Exercise the real home page, profile tabs, and virtualized logs with fixture data.
/* global document, window, CustomEvent, requestAnimationFrame */
import assert from "node:assert/strict";

const { chromium } = await import(process.env.PLAYWRIGHT_MODULE || "playwright");
const origin = process.env.FIXTURE_ORIGIN || "http://127.0.0.1:8317";
const browser = await chromium.launch();

try {
  const page = await browser.newPage({ viewport: { width: 1360, height: 850 } });
  const home = '[data-page="home"][aria-hidden="false"]';
  const logSelector = `${home} [data-home-section="logs"] [role="list"]`;
  const logs = page.locator(logSelector);
  const follow = page.locator(home).getByRole("button", { name: "自动滚动", exact: true });
  const selectProfile = (id) => page.locator(`#tab-${id}`).click();
  const append = (configId, message) =>
    page.evaluate(
      async (detail) => {
        window.dispatchEvent(new CustomEvent("fixture:profile-log", { detail }));
        await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      },
      { configId, message }
    );
  const expectLatest = (message) =>
    page.waitForFunction(
      ({ selector, message }) => {
        const list = document.querySelector(selector);
        if (!list || list.scrollHeight <= list.clientHeight) return false;
        const latest = Array.from(list.querySelectorAll(".script-log-message")).at(-1);
        return (
          latest?.textContent?.includes(message) &&
          list.scrollHeight - list.clientHeight - list.scrollTop <= 1 &&
          latest.getBoundingClientRect().bottom <= list.getBoundingClientRect().bottom + 1
        );
      },
      { selector: logSelector, message },
      { timeout: 7500 }
    );
  const initialTail = "080  Stage ended";
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));

  await page.goto(`${origin}/tests/browser/workspace.html?lang=zh&logFollow=1`);
  await logs.waitFor({ timeout: 30_000 });
  await expectLatest(initialTail);
  await selectProfile("beta");
  await expectLatest(initialTail);
  await selectProfile("alpha");
  await expectLatest(initialTail);

  await append("beta", "Latest log for the hidden beta profile");
  await selectProfile("beta");
  await expectLatest("Latest log for the hidden beta profile");
  await append("beta", "A live log after switching profiles\nSecond line of the latest entry");
  await expectLatest("Second line of the latest entry");
  await page.setViewportSize({ width: 1280, height: 730 });
  await expectLatest("Second line of the latest entry");

  await follow.click();
  assert.equal(await follow.getAttribute("aria-pressed"), "false");
  await logs.evaluate((list) => {
    list.scrollTop = 0;
  });
  await append("beta", "A log received while following is disabled");
  assert.equal(await logs.evaluate((list) => list.scrollTop), 0);
  await selectProfile("alpha");
  await selectProfile("beta");
  await logs.waitFor();
  assert.equal(await logs.evaluate((list) => list.scrollTop), 0);

  await follow.click();
  await expectLatest("A log received while following is disabled");
  assert.deepEqual(errors, []);
  console.log("PASS cached profile switches, live and multiline logs, resize, and follow toggle");
} finally {
  await browser.close();
}

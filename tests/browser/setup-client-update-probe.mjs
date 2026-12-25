// Run against a desktop Tauri-mode Vite server. All native commands are simulated.
/* global window, performance, URL */
import assert from "node:assert/strict";

const { chromium } = await import(process.env.PLAYWRIGHT_MODULE || "playwright");
const browser = await chromium.launch({ headless: true, channel: process.env.PLAYWRIGHT_CHANNEL });
async function testSetupUpdate(configured, portable = false) {
  const page = await browser.newPage();
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.addInitScript(({ configured, portable }) => {
    let callbackId = 0;
    window.nativeCalls = [];
    window.installPaths = {};
    window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
    window.__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main" } },
      transformCallback: () => ++callbackId,
      unregisterCallback() {},
      async invoke(command, args) {
        window.nativeCalls.push(command);
        switch (command) {
          case "plugin:event|listen":
            return args.handler;
          case "plugin:store|set":
            if (args.key === "base_dir") window.installPaths.stored = args.value;
            return;
          case "plugin:store|get":
            return [null, false];
          case "plugin:store|keys":
          case "plugin:store|entries":
            return [];
          case "plugin:app|version":
            return "0.1.0";
          case "updater_get_storage_state":
            return { storePath: "/fixture/store.json", portable };
          case "updater_terminal_snapshot":
            return {};
          case "updater_update_config":
            window.installPaths.config = args.request.baasRootPath;
            return { general: {}, paths: { baas_root_path: "/fixture" } };
          case "updater_start_workflow":
            window.installPaths.workflow = args.request.installPath;
            return null;
          case "updater_get_startup_state":
            return {
              configPath: "/fixture/setup.toml",
              config: { general: {} },
              defaultInstallPath: "/fixture",
              installPath: "/fixture",
              baasRootExistsNonEmpty: configured,
              portable,
            };
          case "tauri_client_check_update":
            return {
              updateAvailable: Boolean(window.releaseAvailable),
              version: window.releaseAvailable ? "9.0.0" : null,
              lastChecked: Date.now(),
            };
          case "tauri_client_download_and_install":
            args.onEvent.onmessage({ event: "Started", data: { contentLength: 100 } });
            args.onEvent.onmessage({ event: "Progress", data: { chunkLength: 51 } });
            await new Promise((resolve) => {
              window.finishDownload = resolve;
            });
            args.onEvent.onmessage({ event: "Finished" });
            return true;
          default:
            return null;
        }
      },
    };
  }, { configured, portable });
  await page.goto(process.env.FIXTURE_ORIGIN || "http://127.0.0.1:8191");
  if (configured) {
    await page.waitForFunction(() => window.nativeCalls.includes("updater_start_workflow"));
    assert.deepEqual(await page.evaluate(() => window.installPaths), {
      stored: portable ? "." : "/fixture",
      config: "/fixture",
      workflow: "/fixture",
    });
    await page.getByRole("button", { name: "Back to setup" }).click();
  }
  const installer = page.locator('[data-installer-phase="settings"]');
  const panel = installer.getByRole("region", { name: "Client version", exact: true });
  await panel.waitFor();
  await page.evaluate(async () => {
    window.releaseAvailable = true;
    const storeModule = performance
      .getEntriesByType("resource")
      .find((entry) => new URL(entry.name).pathname === "/src/store/WebsocketStore.ts");
    const { useWebSocketStore } = await import(storeModule.name);
    useWebSocketStore.setState({
      trigger() {
        throw new Error("Setup has no connected backend");
      },
    });
  });
  await panel.getByRole("button", { name: "Check for updates" }).click();
  await panel.getByRole("button", { name: "Client update", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Client update" });
  await dialog.locator('progress[value="51"]').waitFor();
  assert.equal(await installer.evaluate((node) => node.inert), true);
  await page.evaluate(() => window.finishDownload());
  await page.waitForFunction(() => window.nativeCalls.includes("plugin:process|restart"));
  assert.equal(await installer.evaluate((node) => node.inert), true);
  assert.equal(
    await page.evaluate(
      () => window.nativeCalls.filter((cmd) => cmd === "updater_start_workflow").length
    ),
    configured ? 1 : 0
  );
  assert.deepEqual(errors, []);
  await page.close();
}

try {
  await testSetupUpdate(false);
  await testSetupUpdate(true);
  await testSetupUpdate(true, true);
  console.log("PASS client updates from fresh setup and an interrupted backend startup");
} finally {
  await browser.close();
}

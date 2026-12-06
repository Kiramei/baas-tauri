// Run against a desktop Tauri-mode Vite server; the updater and script sessions are simulated.
/* global window, document, sessionStorage, performance, URL, Event */
import assert from "node:assert/strict";

const { chromium } = await import(process.env.PLAYWRIGHT_MODULE || "playwright");
const browser = await chromium.launch({ headless: true, channel: process.env.PLAYWRIGHT_CHANNEL });
const page = await browser.newPage();
const errors = [];
page.on("pageerror", (error) => errors.push(error.message));

try {
  // The probe deliberately reloads the real app. Ignore Vite file-change/optimization reloads.
  await page.routeWebSocket(
    (url) => url.searchParams.has("token"),
    () => {}
  );
  await page.addInitScript(() => {
    const callbacks = new Map();
    const listeners = new Map();
    let callbackId = 0;
    const profileState = () => JSON.parse(sessionStorage.fixtureStore ?? "{}");
    const settings = () =>
      JSON.parse(
        sessionStorage.fixtureSourceSettings ??
          '{"channel":"stable","backend_update_source":"auto","mirrorc_cdk_configured":true}'
      );
    const hidden = () => sessionStorage.fixtureHidden === "true";
    Object.defineProperty(document, "hasFocus", { value: () => !hidden() });
    Object.defineProperty(document, "visibilityState", {
      get: () => (hidden() ? "hidden" : "visible"),
    });
    Object.defineProperty(document, "hidden", { get: hidden });
    if (hidden() && sessionStorage.fixtureUpdated) {
      // Hidden WebView windows can suspend animation frames across a document reload.
      const request = window.requestAnimationFrame.bind(window);
      const cancel = window.cancelAnimationFrame.bind(window);
      const queued = new Map();
      let nextId = 0;
      window.requestAnimationFrame = (callback) => {
        queued.set(++nextId, callback);
        return nextId;
      };
      window.cancelAnimationFrame = (id) => queued.delete(id);
      window.foregroundFixture = () => {
        delete sessionStorage.fixtureHidden;
        window.requestAnimationFrame = request;
        window.cancelAnimationFrame = cancel;
        queued.forEach((callback) => request(callback));
        document.dispatchEvent(new Event("visibilitychange"));
        window.dispatchEvent(new Event("focus"));
      };
    }
    window.backgroundFixture = () => {
      sessionStorage.fixtureHidden = "true";
      window.dispatchEvent(new Event("blur"));
      document.dispatchEvent(new Event("visibilitychange"));
      const onBlur = callbacks.get(listeners.get("tauri://blur"));
      onBlur?.({ event: "tauri://blur", payload: null });
    };
    window.record = (name) => {
      const calls = JSON.parse(sessionStorage.fixtureCalls ?? "[]");
      calls.push(name);
      sessionStorage.fixtureCalls = JSON.stringify(calls);
    };
    window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
    window.__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main" } },
      transformCallback(fn) {
        callbacks.set(++callbackId, fn);
        return callbackId;
      },
      unregisterCallback() {},
      async invoke(command, args) {
        const saved = profileState();
        switch (command) {
          case "plugin:event|listen":
            listeners.set(args.event, args.handler);
            return args.handler;
          case "plugin:store|load":
            return 1;
          case "plugin:store|entries":
            return Object.entries({
              uiSettings: {
                lang: "en",
                autoEnterAfterInstall: false,
                idleAutoUpdate: !new URL(window.location.href).searchParams.has("sourceSettings"),
                lowPerformanceMode: new URL(window.location.href).searchParams.has(
                  "lowPerformance"
                ),
              },
              ...saved,
            });
          case "plugin:store|set":
            saved[args.key] = args.value;
            sessionStorage.fixtureStore = JSON.stringify(saved);
            return;
          case "plugin:store|delete":
            delete saved[args.key];
            sessionStorage.fixtureStore = JSON.stringify(saved);
            return;
          case "plugin:window|is_focused":
          case "plugin:window|is_visible":
            return sessionStorage.fixtureHidden !== "true";
          case "plugin:window|is_minimized":
            return sessionStorage.fixtureHidden === "true";
          case "plugin:app|version":
            return "0.0.12.post1";
          case "tauri_client_check_update":
            return { updateAvailable: false, version: null };
          case "updater_get_storage_state":
            return { storePath: "/fixture/store.json", portable: false };
          case "updater_get_startup_state":
            return {
              configPath: "/fixture/setup.toml",
              config: { general: { ...settings(), transport: "shm" } },
              defaultInstallPath: "/fixture",
              installPath: "/fixture",
              baasRootExistsNonEmpty: true,
              portable: false,
            };
          case "updater_update_config": {
            const general = settings();
            if (args.request.backendUpdateSource) {
              general.backend_update_source = args.request.backendUpdateSource;
              window.record("source:" + general.backend_update_source);
            }
            if (args.request.channel) general.channel = args.request.channel;
            if (args.request.mirrorcCdk !== undefined) {
              general.mirrorc_cdk_configured = Boolean(args.request.mirrorcCdk);
            }
            sessionStorage.fixtureSourceSettings = JSON.stringify(general);
            return { general };
          }
          case "updater_check_version": {
            const { backend_update_source: method, channel } = settings();
            window.record("check:" + method);
            return {
              local: "a".repeat(40),
              remote: "a".repeat(40),
              updateAvailable: false,
              method: method === "auto" ? "gitee" : method,
              channel,
            };
          }
          case "updater_terminal_snapshot":
            return {};
          case "updater_start_workflow": {
            const workflowCalls = JSON.parse(sessionStorage.fixtureWorkflows ?? "[]");
            workflowCalls.push(args.request.backendUpdate ?? null);
            sessionStorage.fixtureWorkflows = JSON.stringify(workflowCalls);
            window.record("workflow");
            window.ready = true;
            return;
          }
          case "splash_off":
            window.record("splash_off");
            return;
          default:
            return null;
        }
      },
    };
    window.connectFixtureBackend = () =>
      callbacks.get(listeners.get("updater://backend-ready"))({
        event: "updater://backend-ready",
        payload: { baseBackendAddr: "127.0.0.1", baseBackendPort: 8192 },
      });
  });

  async function finishWorkflow() {
    await page.waitForFunction(() => window.ready === true, undefined, { polling: 100 });
    await page.evaluate(async () => {
      const module = performance
        .getEntriesByType("resource")
        .find((entry) => new URL(entry.name).pathname === "/src/store/WebsocketStore.ts");
      const { useWebSocketStore: store } = await import(module.name);
      const laggingMirror = new URL(window.location.href).searchParams.has("laggingMirror");
      const versionReport = () => ({
        local: sessionStorage.fixtureUpdated && !laggingMirror ? "new" : "old",
        remote: "new",
        channel: "stable",
        method: laggingMirror ? "mirrorc" : "github",
      });
      store.setState({
        startAuthFlow: async () => store.setState({ _auth_phase: "authenticated" }),
        init: async () =>
          store.setState({
            _client_data_ready: true,
            _all_data_initialized: true,
            _initiating: false,
            configStore: { a: {}, b: {} },
            _receivedSnapshots: { "config:a": true, "config:b": true },
            connections: { trigger: { readyState: 1 } },
            versionStore: versionReport(),
          }),
        trigger(request, callback) {
          if (request.command === "status") {
            callback({
              status: "ok",
              data: {
                a: { running: true, current_task: null, waiting_tasks: [], run_mode: "scheduler" },
                b: { running: false, current_task: null, waiting_tasks: [] },
              },
            });
          } else if (
            ["stop_all_tasks", "start_scheduler", "stop_scheduler"].includes(request.command)
          ) {
            if (request.command === "stop_all_tasks") sessionStorage.fixtureUpdated = "true";
            window.record(request.command + (request.config_id ? ":" + request.config_id : ""));
            callback({ status: "ok", data: {} });
          }
          return request.timestamp;
        },
      });
      window.publishFixtureVersion = () => store.setState({ versionStore: versionReport() });
      window.connectFixtureBackend();
    });
  }

  const origin = process.env.FIXTURE_ORIGIN || "http://127.0.0.1:8191";
  const homeButton = page.getByRole("button", { name: "Open Home", exact: true });
  for (const scenario of ["lowPerformance", "", "laggingMirror"]) {
    const backgroundBeforeReload = scenario === "lowPerformance";
    const laggingMirror = scenario === "laggingMirror";
    await page.goto(origin + (scenario ? "/?" + scenario : "/"));
    await finishWorkflow();
    // Ordinary startup waits for the explicit entry action.
    await homeButton.waitFor();
    await homeButton.click();
    await page.locator(".app-layout").waitFor();
    if (backgroundBeforeReload) {
      await page.evaluate(() => window.backgroundFixture());
    }

    await page.waitForFunction(
      () =>
        window.ready &&
        performance.getEntriesByType("navigation")[0].type === "reload" &&
        sessionStorage.fixtureUpdated,
      undefined,
      { polling: 100 }
    );
    if (laggingMirror) {
      // The update has been invoked, but the installed version has not changed.
      await page.reload();
    }
    await finishWorkflow();
    if (!backgroundBeforeReload) {
      // A completed automatic update in a focused window still offers manual entry.
      await homeButton.waitFor();
      await page.evaluate(() => window.backgroundFixture());
    }

    await page.waitForFunction(
      () => {
        const calls = JSON.parse(sessionStorage.fixtureCalls);
        return (
          calls.includes("stop_scheduler:b") &&
          !JSON.parse(sessionStorage.fixtureStore).idleBackendUpdateResume
        );
      },
      undefined,
      { timeout: 10000, polling: 100 }
    );
    const calls = await page.evaluate(() => JSON.parse(sessionStorage.fixtureCalls));
    assert.deepEqual(
      calls.filter((c) => c.includes("scheduler") || c === "stop_all_tasks"),
      ["stop_all_tasks", "start_scheduler:a", "stop_scheduler:b"]
    );
    if (backgroundBeforeReload) {
      await page.waitForFunction(
        () =>
          document.hidden &&
          document.documentElement.classList.contains("low-performance-mode") &&
          document.querySelector(".app-layout") &&
          !document.querySelector("[data-installer-phase]"),
        undefined,
        { polling: 100, timeout: 5000 }
      );
      await page.evaluate(() => window.foregroundFixture());
      await page.locator("#baas-startup-shell").waitFor({ state: "detached", timeout: 3000 });
    }
    await homeButton.waitFor({ state: "detached" });
    if (laggingMirror) {
      // More than the former retry cooldown, with another check reporting the same SHA.
      await page.evaluate(() => {
        const now = Date.now.bind(Date);
        Date.now = () => now() + 6 * 60_000;
        window.publishFixtureVersion();
      });
      await page.waitForTimeout(5_000);
    }
    const workflows = await page.evaluate(() => JSON.parse(sessionStorage.fixtureWorkflows));
    assert.deepEqual(workflows, [
      null,
      {
        mode: "checked",
        channel: "stable",
        version: "new",
        source: laggingMirror ? "mirrorc" : "github",
      },
      ...(laggingMirror ? [{ mode: "resume" }] : []),
    ]);
    const stops = await page.evaluate(
      () =>
        JSON.parse(sessionStorage.fixtureCalls).filter((call) => call === "stop_all_tasks").length
    );
    assert.equal(stops, 1);
    assert.deepEqual(errors, []);
    console.log(
      "PASS",
      laggingMirror
        ? "lagging mirror: one checked workflow across reloads and repeated version reports"
        : scenario
          ? "background through reload: restored both schedulers without clicking Open Home"
          : "background after ready: restored both schedulers without clicking Open Home"
    );
    await page.evaluate(() => sessionStorage.clear());
  }

  await page.goto(origin + "/?sourceSettings");
  await finishWorkflow();
  await homeButton.click();
  await page.locator(".app-layout").waitFor();
  await page.getByRole("button", { name: "Preferences", exact: true }).click();
  await page.getByRole("button", { name: "Updates", exact: true }).first().click();
  const source = page.getByRole("combobox", { name: "Update Source", exact: true });
  assert.equal((await source.innerText()).trim(), "Automatic");
  assert.equal(await page.getByRole("combobox", { name: "Source connectivity" }).count(), 0);
  for (const [label, name] of [
    ["Gitee", "gitee"],
    ["MirrorC", "mirrorc"],
  ]) {
    await source.click();
    await page.getByRole("option", { name: label, exact: true }).click();
    await page.waitForFunction(
      (selected) => JSON.parse(sessionStorage.fixtureCalls).includes("check:" + selected),
      name
    );
    assert.equal((await source.innerText()).trim(), label);
  }
  const settingsCalls = await page.evaluate(() => ({
    calls: JSON.parse(sessionStorage.fixtureCalls),
    config: JSON.parse(sessionStorage.fixtureSourceSettings),
  }));
  assert.equal(settingsCalls.config.mirrorc_cdk_configured, true);
  assert.equal(settingsCalls.calls.filter((call) => call === "workflow").length, 1);
  assert.deepEqual(errors, []);
  console.log(
    "PASS source preferences: one selector, native source persistence, no same-version update"
  );
} catch (error) {
  console.error("Fixture calls:", await page.evaluate(() => sessionStorage.fixtureCalls));
  console.error(
    "Installer phase:",
    await page
      .locator("[data-installer-phase]")
      .getAttribute("data-installer-phase", { timeout: 1500 })
      .catch(() => null)
  );
  console.error("Static shell count:", await page.locator("#baas-startup-shell").count());
  console.error("Buttons:", await page.getByRole("button").allTextContents());
  console.error("Page errors:", errors);
  throw error;
} finally {
  await browser.close();
}

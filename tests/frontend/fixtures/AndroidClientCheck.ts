import assert from "node:assert/strict";
import { mock } from "bun:test";

Object.assign(globalThis, {
  __WITH_TAURI__: true,
  __WITH_ANDROID__: true,
  __WITH_WEBUI__: false,
  __APP_VERSION__: "0.0.14.post2",
});

let checks = 0;
let disabled = false;
let available = true;
let offline = false;
mock.module("@tauri-apps/api/app", () => ({ getVersion: async () => "0.0.14.post2" }));
mock.module("../../../src/shared/StorageManager.ts", () => ({
  default: { get: () => null, set() {}, init: async () => {} },
}));
mock.module("../../../src/shared/TauriInvoke", () => ({
  invoke: async (command: string) => {
    if (command === "updater_get_startup_state")
      return { config: { general: { no_update: disabled } } };
    assert.equal(command, "tauri_client_check_update");
    checks++;
    if (offline) throw new Error("offline");
    return {
      version: "0.0.14.post3",
      androidPackageAvailable: available,
      updateAvailable: available,
      lastChecked: Date.now(),
    };
  },
}));

const { checkAndroidClientAlongsideBackend: check, useWebSocketStore: store } =
  await import("../../../src/store/WebsocketStore");
const report = () => store.getState().versionStore.tauri;
const completed = () =>
  new Promise<void>((resolve) => {
    if (!report()?.checking) return resolve();
    const unsubscribe = store.subscribe(() => {
      if (report()?.checking) return;
      unsubscribe();
      resolve();
    });
  });

assert.equal(check(), undefined);
assert.equal(report()?.checking, true);
check(true);
await completed();
assert.equal(checks, 1);
assert.equal(report()?.updateAvailable, true);
check();
assert.equal(report()?.checking, false);

available = false;
check(true);
await completed();
assert.equal(checks, 2);
assert.equal(report()?.missingPackage, true);
offline = true;
check(true);
await completed();
assert.equal(report()?.error, "offline");
assert.equal(report()?.updateAvailable, false);
disabled = true;
check(true);
await completed();
assert.equal(report()?.disabled, true);
assert.equal(checks, 3);

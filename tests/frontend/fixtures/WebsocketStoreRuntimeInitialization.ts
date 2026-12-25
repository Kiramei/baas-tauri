import assert from "node:assert/strict";
import { mock } from "bun:test";

Object.assign(globalThis, {
  __WITH_TAURI__: true,
  __WITH_ANDROID__: false,
  __WITH_WEBUI__: false,
  __APP_VERSION__: "test",
});
const startupKind = process.argv[2];
const started: string[] = [];
const profileConfigs: Record<string, { name: string; autostart?: boolean }> = {
  alpha: { name: "Alpha", autostart: true },
  beta: { name: "Beta", autostart: true },
  disabled: { name: "Disabled", autostart: false },
  legacy: { name: "Legacy" },
  running: { name: "Running", autostart: true },
  default_config: { name: "Template", autostart: true },
};
const webviewStorage = new Map<string, string>();
if (startupKind === "reloaded") webviewStorage.set("baas:desktop-autostart", "true");
Object.defineProperty(globalThis, "sessionStorage", {
  configurable: true,
  value: {
    getItem: (key: string) => webviewStorage.get(key) ?? null,
    setItem: (key: string, value: string) => webviewStorage.set(key, value),
  },
});
const savedSettings = new Map<string, unknown>([["base_dir", "/baas"]]);
if (startupKind === "restoring") {
  savedSettings.set("idleBackendUpdateResume", {
    schema: 1,
    root: "/baas",
    running: { alpha: false, beta: true },
  });
}

const failure = {
  status: "failed",
  stage: "ocr",
  message: "Load model ch_PP-OCRv4_det_infer.onnx failed: Protobuf parsing failed.",
  log_path: "config/logs/baas-service.jsonl",
};
const failedStatus = { is_all_data_initialized: false, runtime_initialization: failure };
let snapshot: Record<string, unknown> | undefined = failedStatus;
let provideData = false;
let restartCount = 0;
let publish!: (message: unknown) => void;

mock.module("../../../src/transport/factory", () => ({
  configuredTransportMode: async () => "pipe",
  normalizeTransportMode: () => "pipe",
  startBackendTransport: async () => {
    restartCount++;
    return {};
  },
  openBackendChannel: async ({ name }: { name: string }) => {
    let receive: (message: unknown) => void;
    return {
      readyState: 1,
      connect(callback: typeof receive) {
        receive = callback;
        if (name === "provider") {
          publish = receive;
          if (snapshot) receive({ type: "status", status: snapshot });
          receive({
            type: "status",
            status: { running: { config_id: "running", running: true } },
          });
        }
      },
      sendJson(request: Record<string, string>) {
        if (name === "trigger" && request.command === "start_scheduler") {
          assert.equal(store.getState()._all_data_initialized, true);
          assert.equal(store.getState()._receivedSnapshots[`config:${request.config_id}`], true);
          assert.equal(store.getState()._receivedSnapshots[`event:${request.config_id}`], true);
          started.push(request.config_id);
          receive({
            type: "command_response",
            command: request.command,
            status: "ok",
            timestamp: request.timestamp,
            data: { status: "started" },
          });
        }
        if (name !== "sync" || !provideData) return;
        if (request.type === "list")
          receive({ type: "config_list", data: Object.keys(profileConfigs) });
        if (request.type === "pull")
          receive({
            ...request,
            type: "snapshot",
            data:
              request.resource === "config" ? profileConfigs[request.resource_id] : { ready: true },
          });
      },
      close() {},
    };
  },
}));
mock.module("../../../src/shared/StorageManager.ts", () => ({
  default: { get: (key: string) => savedSettings.get(key), set() {}, init: async () => {} },
}));
mock.module("../../../src/shared/TauriInvoke", () => ({
  invoke: async () => ({ config: { general: { no_update: true } } }),
}));
const { useWebSocketStore: store, waitForNormal, markDesktopAutostartHandled } =
  await import("../../../src/store/WebsocketStore");
if (startupKind === "lightweight") {
  assert.equal(webviewStorage.size, 0);
  markDesktopAutostartHandled();
  assert.equal(webviewStorage.get("baas:desktop-autostart"), "true");
}
store.setState({ _auth_phase: "authenticated", transportMode: "pipe" });
const guard = setTimeout(() => {
  console.error("Authenticated backend initialization stayed pending after OCR failed");
  process.exit(1);
}, 2500);
try {
  // The failure can be replayed while opening the provider, before any sync data is available.
  await store.getState().init();
  assert.equal(store.getState()._runtime_failure?.message, failure.message);
  assert.equal(store.getState()._runtime_failure?.log_path, failure.log_path);
  assert.equal(store.getState()._all_data_initialized, false);
  assert.equal(store.getState()._auth_phase, "authenticated");
  // The same failure can arrive live after independent sync snapshots have all arrived.
  snapshot = undefined;
  provideData = true;
  await store.getState().setTransportMode("pipe");
  publish({ type: "status", status: failedStatus });
  await waitForNormal(
    () => store.getState()._initiating,
    (busy) => !busy,
    1000
  );
  assert.equal(store.getState()._runtime_failure?.message, failure.message);
  assert.deepEqual(started, [], "failed startup must not start any profile scheduler");
  // After repair, even a warm provider publishing legacy readiness on connection must complete sync.
  snapshot = { is_all_data_initialized: true };
  await store.getState().setTransportMode("pipe");
  await waitForNormal(
    () => store.getState()._initiating,
    (busy) => !busy,
    1000
  );
  assert.equal(restartCount, 2);
  assert.equal(store.getState()._runtime_failure, null);
  assert.equal(store.getState()._all_data_initialized, true);
  assert.equal(store.getState()._client_data_ready, true);
  const expectedStarts = startupKind === "fresh" ? ["alpha", "beta"] : [];
  assert.deepEqual(started, expectedStarts);

  // A reconnect in this document must not start a stopped profile again, even without storage.
  webviewStorage.clear();
  savedSettings.delete("idleBackendUpdateResume");
  await store.getState().setTransportMode("pipe");
  await waitForNormal(() => store.getState()._client_data_ready, Boolean, 1000);
  assert.deepEqual(started, expectedStarts);

  // A legacy backend that never reports OCR success must also release the installer.
  snapshot = undefined;
  const schedule = globalThis.setTimeout;
  globalThis.setTimeout = ((cb, ms, ...args) =>
    schedule(cb, ms === 90_000 ? 0 : ms, ...args)) as typeof setTimeout;
  try {
    await store.getState().setTransportMode("pipe");
    await waitForNormal(() => store.getState()._runtime_failure, Boolean, 1000);
    assert.equal(store.getState()._all_data_initialized, false);
    assert.equal(store.getState()._auth_phase, "authenticated");
  } finally {
    globalThis.setTimeout = schedule;
  }
} finally {
  clearTimeout(guard);
}

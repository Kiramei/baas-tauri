import assert from "node:assert/strict";
import { mock } from "bun:test";

Object.assign(globalThis, {
  __WITH_TAURI__: true,
  __WITH_ANDROID__: false,
  __WITH_WEBUI__: false,
  __APP_VERSION__: "test",
});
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
        }
      },
      sendJson(request: Record<string, string>) {
        if (name !== "sync" || !provideData) return;
        if (request.type === "list") receive({ type: "config_list", data: [] });
        if (request.type === "pull")
          receive({ ...request, type: "snapshot", data: { ready: true } });
      },
      close() {},
    };
  },
}));
mock.module("../../../src/shared/StorageManager.ts", () => ({
  default: { get: () => null, set() {}, init: async () => {} },
}));
mock.module("../../../src/shared/TauriInvoke", () => ({
  invoke: async () => ({ config: { general: { no_update: true } } }),
}));
const { useWebSocketStore: store, waitForNormal } =
  await import("../../../src/store/WebsocketStore");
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

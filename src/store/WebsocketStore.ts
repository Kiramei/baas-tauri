import { toast } from "sonner";
import { applyResourcePatch } from "@/shared/ResourcePatch";
import { create } from "zustand";
import { ControlConnection, randomUUID, rememberControlSession } from "@/shared/SecureWebSocket";
import {
  configuredTransportMode,
  normalizeTransportMode,
  openBackendChannel,
  startBackendTransport,
} from "@/transport/factory";
import type { BackendChannelName, BackendConnection } from "@/transport/types";
import { subscribeWithSelector } from "zustand/middleware";
import { getTimestampMs, isPlainObject } from "@/shared/GlobalUtilities.ts";
import { useGlobalLogStore } from "@/store/GlobalLogStore";
import { appendLogGroups, createLogBatch, groupLogEntries } from "@/store/LogBatch";
import { createTaskArchive } from "../../baasx/packages/baas-client/src/logHistory";
import { archiveLogs } from "@/store/LaunchLog";
import { t } from "i18next";
import {
  LogItem,
  StatusItem,
  WebSocketState,
  WrappedStatusItem,
  WsCallBackDict,
  WsMessageItem,
  WsName,
} from "@/types/app";
import StorageUtil from "@/shared/StorageManager.ts";
import {
  announceServiceTransportDisconnected,
  transportRecoveryDelay,
} from "@/shared/ServiceTransportEvents";
import { getAndroidAutoPassword } from "@/shared/AndroidAuth";
import { remainingSyncOperations, type SyncPatchOperation } from "@/shared/SyncPatchOrdering";
import { isUserProfileId } from "@/shared/ProfileTabs";
import { publicUpdateSettings } from "@/shared/MirrorCdk";
import { resolveClientVersion } from "@/shared/ClientVersion";
import { compareReleaseVersions } from "@/shared/ReleaseVersion.mjs";
import { mergeExecutionStatus } from "@/shared/ExecutionOutcome";
import { IDLE_UPDATE_RESUME_KEY, isUpdateResumeStateForRoot } from "@/shared/IdleUpdateState";
import {
  beginScriptStatusSource,
  isReplayedStatus,
  publishScriptStatus,
  publishRejectedStopOutcome,
  statusTimestamp,
  trackSchedulerStart,
} from "@/shared/ScriptStatusEvents";

import { resolveBackendAddress } from "@/shared/BackendAddress";

let activeWebSocketBase: string | null = null;

const resolveBase = () =>
  resolveBackendAddress({
    activeBase: activeWebSocketBase,
    configuredBase: import.meta.env.VITE_BAAS_WS_BASE as string | undefined,
    webui: !__WITH_TAURI__ && !__WITH_ANDROID__,
    android: __WITH_ANDROID__,
    storedAddress: StorageUtil.get<string>("baseBackendAddr"),
    storedPort: StorageUtil.get<number | string>("baseBackendPort"),
    location: typeof window !== "undefined" ? window.location : undefined,
  });

export const resolveHttpBase = () => {
  const wsBase = resolveBase();
  if (wsBase.startsWith("wss://")) return `https://${wsBase.slice("wss://".length)}`;
  if (wsBase.startsWith("ws://")) return `http://${wsBase.slice("ws://".length)}`;
  return wsBase;
};

const { appendGlobalLog, appendGlobalLogs } = useGlobalLogStore.getState();
// Android persists tasks in its service, including while the WebView is gone.
const archiveTasks = __WITH_TAURI__ && !__WITH_ANDROID__ ? createTaskArchive(archiveLogs) : null;
const DESKTOP_AUTOSTART_KEY = "baas:desktop-autostart";
let desktopAutostartHandled = false;

/** A replacement WebView has fresh session storage but this is still the same app launch. */
export function markDesktopAutostartHandled() {
  if (desktopAutostartHandled) return true;
  desktopAutostartHandled = true;
  try {
    if (sessionStorage.getItem(DESKTOP_AUTOSTART_KEY)) return true;
    sessionStorage.setItem(DESKTOP_AUTOSTART_KEY, "true");
  } catch {
    // Keep the in-memory guard even if storage is unavailable.
  }
  return false;
}

function startConfiguredSchedulers(state: WebSocketState) {
  if (state.connections.trigger?.readyState !== 1 || markDesktopAutostartHandled()) return;

  // The idle updater restores the schedulers' prior state when it reloads the workspace.
  if (
    isUpdateResumeStateForRoot(
      StorageUtil.get(IDLE_UPDATE_RESUME_KEY),
      String(StorageUtil.get("base_dir") ?? "")
    )
  ) {
    return;
  }

  for (const [id, config] of Object.entries<{ autostart?: boolean } | null>(state.configStore)) {
    if (!isUserProfileId(id) || config?.autostart !== true || state.statusStore[id]?.running) {
      continue;
    }

    const reportError = (detail: unknown) => {
      appendGlobalLog({
        time: new Date().toISOString(),
        level: "error",
        message: `Could not auto-start scheduler for ${id}: ${String(detail)}`,
      });
    };
    try {
      state.trigger(
        { command: "start_scheduler", config_id: id, timestamp: getTimestampMs(), payload: {} },
        (response) => {
          if (response?.status === "error") reportError(response.error);
        }
      );
    } catch (error) {
      reportError(error);
    }
  }
}

const UPDATE_CHECK_INTERVAL_MS = 60 * 1000;
let backendUpdaterPollTimer: ReturnType<typeof setInterval> | null = null;
let backendUpdaterPollDelayTimer: ReturnType<typeof setTimeout> | null = null;
let backendUpdaterChecking = false;
let nativeBackendVersionCheck: symbol | null = null;
let tauriUpdaterPollTimer: ReturnType<typeof setInterval> | null = null;
let tauriUpdaterChecking = false;
let tauriUpdaterNotifiedVersion: string | null = null;
let transportStartup: {
  mode: "websocket" | "pipe" | "shm";
  promise: ReturnType<typeof startBackendTransport>;
} | null = null;
let transportStartupFailureAt = 0;
let transportGeneration = 0;
const pendingLogBatches = new Set<ReturnType<typeof createLogBatch>>();
const flushPendingLogBatches = () => {
  for (const batch of pendingLogBatches) batch.flush();
};
const invalidateTransportGeneration = () => {
  // Preserve received rows before old connections become stale during recovery.
  flushPendingLogBatches();
  pendingLogBatches.clear();
  transportGeneration += 1;
  beginScriptStatusSource();
  connectionOpenPromises.clear();
  pendingSyncPatches.clear();
};
let transportRecoveryEpoch = 0;
let transportRecoveryPromise: Promise<void> | null = null;
let transportRecoveryMustRestart = false;
let transportRecoveryRestarting = false;
let transportOutageAnnounced = false;
let transportSwitching = false;
const desiredConnectionNames = new Set<WsName>();
const connectionOpenPromises = new Map<WsName, Promise<void>>();
const MAX_SYNC_PATCH_RETRIES = 3;

type PendingSyncPatch = {
  resource: string;
  resourceId: string;
  ops: SyncPatchOperation[];
  retries: number;
  sequence: number;
  acknowledgementInvalidated?: boolean;
};

const pendingSyncPatches = new Map<number, PendingSyncPatch>();
export const waitForPendingSyncPatches = () =>
  waitForNormal(() => pendingSyncPatches.size, (size) => size === 0, 3000);
let lastRequestTimestamp = 0;

const commandTimestamp = (requested: number, state: WebSocketState): number => {
  // Keep IDs exact across JS/native/Python JSON boundaries. Fractional
  // timestamps are not reliable callback keys; concurrent commands share a ms.
  const integer = Math.trunc(requested);
  let timestamp = Math.max(
    Number.isSafeInteger(integer) && integer > 0 ? integer : Date.now(),
    lastRequestTimestamp + 1
  );
  while (
    pendingSyncPatches.has(timestamp) ||
    state.pendingCallbacks[timestamp] ||
    state.pendingStreamCallbacks[timestamp] ||
    state.pendingBinaryCallbacks[timestamp]
  )
    timestamp += 1;
  if (!Number.isSafeInteger(timestamp)) throw new Error("Backend request ID limit reached");
  lastRequestTimestamp = timestamp;
  return timestamp;
};

/** Coalesces transport startup requests emitted by multiple mounted desktop pages. */
const startManagedBackendTransport = async (mode: "websocket" | "pipe" | "shm") => {
  if (Date.now() - transportStartupFailureAt < 5_000) {
    throw new Error("Backend transport startup is cooling down after a failure");
  }
  if (transportStartup) {
    if (transportStartup.mode === mode) return transportStartup.promise;
    await transportStartup.promise.catch(() => undefined);
  }
  const promise = startBackendTransport(mode);
  transportStartup = { mode, promise };
  try {
    const startup = await promise;
    transportStartupFailureAt = 0;
    return startup;
  } catch (error) {
    transportStartupFailureAt = Date.now();
    throw error;
  } finally {
    if (transportStartup?.promise === promise) transportStartup = null;
  }
};

export const isTauriNoUpdateEnabled = async (): Promise<boolean> => {
  if (!__WITH_TAURI__) return false;
  try {
    const { invoke } = await import("@/shared/TauriInvoke");
    const startup = await invoke<any>("updater_get_startup_state");
    const general = startup?.config?.general ?? {};
    return Boolean(general.no_update ?? general.noUpdate ?? false);
  } catch {
    return false;
  }
};

const checkBackendUpdater = async () => {
  if (__WITH_TAURI__) {
    if (nativeBackendVersionCheck) return;
    const check = Symbol();
    nativeBackendVersionCheck = check;
    const resetTimer = setTimeout(() => {
      if (nativeBackendVersionCheck === check) nativeBackendVersionCheck = null;
    }, 30_000);
    try {
      const { invoke } = await import("@/shared/TauriInvoke");
      const report = await invoke<any>("updater_check_version", { request: {} });
      if (nativeBackendVersionCheck !== check) return;
      useWebSocketStore.setState((state) => ({
        ...state,
        versionStore: {
          ...state.versionStore,
          local: report.local,
          remote: report.remote,
          updateAvailable:
            report.updateAvailable ?? report.update_available ?? report.local !== report.remote,
          channel: report.channel ?? state.versionStore.channel,
          method: report.method ?? state.versionStore.method,
          error: null,
          checking: false,
          lastChecked: Date.now(),
        },
      }));
    } catch (error) {
      if (nativeBackendVersionCheck !== check) return;
      appendGlobalLog({
        level: "warning",
        message: `Backend updater check failed: ${
          error instanceof Error ? error.message : String(error)
        }`,
      } as any);
      useWebSocketStore.setState((state) => ({
        ...state,
        versionStore: {
          ...state.versionStore,
          checking: false,
          error: error instanceof Error ? error.message : String(error),
          lastChecked: Date.now(),
        },
      }));
    } finally {
      clearTimeout(resetTimer);
      if (nativeBackendVersionCheck === check) nativeBackendVersionCheck = null;
    }
    return;
  }

  const store = useWebSocketStore.getState();
  if (
    backendUpdaterChecking ||
    store._auth_phase !== "authenticated" ||
    !store.connections.trigger
  ) {
    return;
  }
  backendUpdaterChecking = true;
  const resetTimer = setTimeout(() => {
    backendUpdaterChecking = false;
  }, 30_000);
  store.trigger(
    {
      timestamp: getTimestampMs(),
      command: "check_for_update",
      payload: {},
    },
    (event) => {
      clearTimeout(resetTimer);
      backendUpdaterChecking = false;
      useWebSocketStore.setState((state) => ({
        ...state,
        versionStore: {
          ...state.versionStore,
          local: event.data?.local,
          remote: event.data?.remote,
          updateAvailable:
            event.data?.update_available ??
            Boolean(event.data?.remote && event.data.local !== event.data.remote),
          branch: event.data?.branch,
          error: event.error ?? event.data?.error ?? null,
          channel: event.data?.channel ?? state.versionStore.channel,
          method: event.data?.method ?? state.versionStore.method,
          checking: false,
          lastChecked: Date.now(),
        },
      }));
    }
  );
};

/** Join the Android poller without making script readiness wait on APK metadata. */
export function checkAndroidClientAlongsideBackend(manual = false) {
  if (!__WITH_ANDROID__ || !__WITH_TAURI__) return;
  const state = useWebSocketStore.getState();
  const apk = state.versionStore.tauri;
  const fresh = apk?.lastChecked && Date.now() - apk.lastChecked < UPDATE_CHECK_INTERVAL_MS;
  if (apk?.checking || (!manual && fresh)) return;
  void state.checkTauriUpdater();
}

export function refreshDesktopBackendVersion() {
  nativeBackendVersionCheck = null;
  useWebSocketStore.setState((state) => ({
    versionStore: { tauri: state.versionStore.tauri, local: "", remote: "", checking: true },
  }));
  void checkBackendUpdater();
}

const startBackendUpdaterPolling = (initialDelayMs = 0) => {
  if (backendUpdaterPollTimer || backendUpdaterPollDelayTimer) return;

  const beginPolling = () => {
    backendUpdaterPollDelayTimer = null;
    void checkBackendUpdater();
    backendUpdaterPollTimer = setInterval(checkBackendUpdater, UPDATE_CHECK_INTERVAL_MS);
  };

  if (initialDelayMs > 0) {
    backendUpdaterPollDelayTimer = setTimeout(beginPolling, initialDelayMs);
    return;
  }

  beginPolling();
};

interface ClientUpdateReport {
  currentVersion: string;
  version: string | null;
  updateAvailable: boolean;
  androidPackageAvailable?: boolean;
  body: string;
  date: string;
  lastChecked: number;
}

const resetConnectionStores = (): Partial<WebSocketState> => ({
  _receivedSnapshots: {},
  connections: {},
  // Runtime sessions belong to the connected backend, unlike saved configs/logs.
  statusStore: {},
  pendingCallbacks: {},
  pendingStreamCallbacks: {},
  pendingBinaryCallbacks: {},
  pendingBinaryQueue: [],
  _all_data_initialized: false,
  _runtime_failure: null,
  _client_data_ready: false,
  _heartbeat_time: 0,
  _initiating: false,
});

const resetDataStores = (): Partial<WebSocketState> => ({
  ...resetConnectionStores(),
  logStore: {},
  configStore: {},
  staticStore: {},
  eventStore: {},
  updateStore: {},
  statusStore: {},
  versionStore: {},
});

/** Persists the dynamic loopback address returned by the managed backend. */
const applyManagedBackendAddress = (startup: {
  baseBackendAddr?: string;
  baseBackendPort?: number;
}) => {
  if (!startup.baseBackendAddr || !startup.baseBackendPort) return;
  activeWebSocketBase = `ws://${startup.baseBackendAddr}:${startup.baseBackendPort}`;
  StorageUtil.set("baseBackendAddr", startup.baseBackendAddr);
  StorageUtil.set("baseBackendPort", startup.baseBackendPort);
};

/** Invalidates close handlers from the old generation and clears business channels. */
const closeBusinessConnections = (closeControl: boolean): number => {
  invalidateTransportGeneration();
  const state = useWebSocketStore.getState();
  Object.values(state.connections).forEach((connection) => void connection?.close());
  if (closeControl) state._control?.close();
  useWebSocketStore.setState((current) => ({
    ...current,
    ...resetConnectionStores(),
    ...(closeControl
      ? {
          _control: null,
          _session: null,
          _auth_phase: "control_connecting" as const,
          _server_verified: false,
        }
      : {}),
  }));
  return transportGeneration;
};

/** Discards channels and callbacks belonging to the previous installer attempt. */
export const resetSetupConnection = (address?: {
  baseBackendAddr: string;
  baseBackendPort: number;
}) => {
  transportRecoveryEpoch += 1;
  desiredConnectionNames.clear();
  closeBusinessConnections(true);
  if (address) applyManagedBackendAddress(address);
  useWebSocketStore.setState({
    ...resetDataStores(),
    _auth_phase: "idle",
    _auth_error: null,
    _server_initialized: false,
    _pwd_epoch: 0,
  });
};

/** Reopens every core channel that the application had requested. */
const connectDesiredChannels = async () => {
  for (const name of ["provider", "sync", "trigger"] as const) {
    if (desiredConnectionNames.has(name)) {
      await useWebSocketStore.getState().connect(name);
    }
  }
};

/** Restores authentication after a managed backend restart. */
const restoreTransportAuthentication = async (mode: "websocket" | "pipe" | "shm") => {
  if (mode !== "websocket") {
    activeWebSocketBase = null;
    useWebSocketStore.setState({
      _auth_phase: "authenticated",
      _auth_error: null,
      _server_initialized: true,
      _server_verified: true,
      _control: null,
      _session: null,
    });
    return true;
  }

  useWebSocketStore.setState({
    _auth_phase: "idle",
    _auth_error: null,
    _server_verified: false,
    _control: null,
    _session: null,
  });
  await useWebSocketStore.getState().startAuthFlow();
  if (useWebSocketStore.getState()._auth_phase === "waiting_password") {
    const password = __WITH_ANDROID__
      ? getAndroidAutoPassword()
      : StorageUtil.get<string>("baasAutoPassword");
    if (!password) return false;
    await useWebSocketStore.getState().submitPassword(password);
  }
  if (useWebSocketStore.getState()._auth_phase !== "authenticated") {
    throw new Error(useWebSocketStore.getState()._auth_error || "Backend authentication failed");
  }
  return true;
};

/** Runs the single coalesced recovery loop shared by WebSocket and Pipe channels. */
const runTransportRecovery = async (epoch: number) => {
  let attempt = 0;
  while (desiredConnectionNames.size > 0 && epoch === transportRecoveryEpoch) {
    const mode = useWebSocketStore.getState().transportMode;
    const restartBackend = transportRecoveryMustRestart;
    transportRecoveryMustRestart = false;
    transportRecoveryRestarting = restartBackend;
    closeBusinessConnections(restartBackend);

    try {
      if (restartBackend) {
        useWebSocketStore.setState({
          _auth_phase: "control_connecting",
          _auth_error: null,
          _server_verified: mode !== "websocket",
        });
        const startup = await startManagedBackendTransport(mode);
        if (epoch !== transportRecoveryEpoch) return;
        if (mode === "websocket") applyManagedBackendAddress(startup);
        const authenticated = await restoreTransportAuthentication(mode);
        if (epoch !== transportRecoveryEpoch) return;
        if (!authenticated) return;
      } else if (mode === "websocket" && !useWebSocketStore.getState()._session) {
        transportRecoveryMustRestart = true;
        continue;
      }

      if (transportRecoveryMustRestart) continue;
      await connectDesiredChannels();
      if (epoch !== transportRecoveryEpoch) return;
      if (transportRecoveryMustRestart) continue;

      transportOutageAnnounced = false;
      transportRecoveryRestarting = false;
      void useWebSocketStore.getState().init();
      return;
    } catch (error) {
      transportRecoveryRestarting = false;
      transportRecoveryMustRestart = true;
      appendGlobalLog({
        level: "warning",
        message: `Backend ${mode} recovery failed: ${
          error instanceof Error ? error.message : String(error)
        }`,
      } as any);
      await new Promise((resolve) => setTimeout(resolve, transportRecoveryDelay(attempt)));
      attempt += 1;
    }
  }
};

/** Requests recovery without allowing concurrent channels to start duplicate restarts. */
const requestTransportRecovery = (restartBackend = false): Promise<void> => {
  if (transportSwitching) return Promise.resolve();
  if (desiredConnectionNames.size === 0) return Promise.resolve();
  if (restartBackend && !transportRecoveryRestarting) {
    transportRecoveryMustRestart = true;
  }
  if (!transportOutageAnnounced) {
    transportOutageAnnounced = true;
    announceServiceTransportDisconnected(useWebSocketStore.getState().transportMode);
  }
  transportRecoveryPromise ??= runTransportRecovery(transportRecoveryEpoch).finally(() => {
    transportRecoveryRestarting = false;
    transportRecoveryPromise = null;
  });
  return transportRecoveryPromise;
};

const connectWithRetry = async (
  name: WsName,
  retryInterval = 1000,
  generation = transportGeneration
) => {
  const { connect } = useWebSocketStore.getState();

  while (
    !transportSwitching &&
    generation === transportGeneration &&
    useWebSocketStore.getState()._auth_phase === "authenticated"
  ) {
    try {
      await connect(name);
      return;
    } catch (error) {
      if (transportSwitching || generation !== transportGeneration) return;
      console.error(`[${name}] connect failed, starting transport recovery`, error);
      await requestTransportRecovery(true);
      if (useWebSocketStore.getState().connections[name]) return;
      await new Promise((resolve) => setTimeout(resolve, retryInterval));
    }
  }
};

export const waitFor = <T>(
  get: () => any,
  subscribe: any,
  selector: (s: any) => T,
  predicate: (val: T) => boolean,
  timeoutMs = Infinity
) => {
  return new Promise<void>((resolve, reject) => {
    const initial = selector(get());
    if (predicate(initial)) {
      resolve();
      return;
    }

    let timer: ReturnType<typeof setTimeout> | null = null;
    const unsub = subscribe(selector, (val: T) => {
      if (predicate(val)) {
        if (timer) clearTimeout(timer);
        unsub();
        resolve();
      }
    });

    if (timeoutMs !== Infinity) {
      timer = setTimeout(() => {
        unsub();
        reject(new Error("waitFor timeout"));
      }, timeoutMs);
    }
  });
};

export const waitForNormal = <T>(
  getter: () => T,
  predicate: (val: T) => boolean,
  timeoutMs = Infinity,
  intervalMs = 50
): Promise<void> => {
  return new Promise((resolve, reject) => {
    const start = Date.now();
    let timer: ReturnType<typeof setInterval> | null = null;

    const check = () => {
      try {
        const val = getter();
        if (predicate(val)) {
          if (timer) clearInterval(timer);
          resolve();
        } else if (Date.now() - start >= timeoutMs) {
          if (timer) clearInterval(timer);
          reject(new Error("waitFor timeout"));
        }
      } catch (error) {
        if (timer) clearInterval(timer);
        reject(error);
      }
    };

    timer = setInterval(check, intervalMs);
    check();
  });
};
void waitForNormal;

export const useWebSocketStore = create<WebSocketState>()(
  subscribeWithSelector((set, get, api) => ({
    transportMode: normalizeTransportMode(undefined),
    setTransportMode: async (mode) => {
      const nextMode = normalizeTransportMode(mode);
      transportSwitching = true;
      transportRecoveryEpoch += 1;
      transportRecoveryMustRestart = false;
      transportRecoveryRestarting = false;
      transportOutageAnnounced = false;
      const pendingRecovery = transportRecoveryPromise;
      if (pendingRecovery) await pendingRecovery.catch(() => undefined);
      closeBusinessConnections(true);
      if (__WITH_TAURI__) {
        try {
          const { invoke } = await import("@/shared/TauriInvoke");
          await invoke("backend_pipe_close_all");
          await invoke("backend_shm_close_all");
        } catch {
          // The pipe manager may not have been started yet.
        }
      }
      set((state) => ({
        ...state,
        ...resetConnectionStores(),
        transportMode: nextMode,
        _auth_phase: "idle",
        _auth_error: null,
        _server_initialized: false,
        _server_verified: false,
        _control: null,
        _session: null,
      }));
      try {
        const startup = await startManagedBackendTransport(nextMode);
        if (nextMode !== "websocket") {
          activeWebSocketBase = null;
          set((state) => ({
            ...state,
            _auth_phase: "authenticated",
            _server_initialized: true,
            _server_verified: true,
          }));
        } else {
          applyManagedBackendAddress(startup);
          transportSwitching = false;
          await get().startAuthFlow();
          await waitForNormal(
            () => get()._auth_phase,
            (phase) =>
              phase === "waiting_password" ||
              phase === "authenticated" ||
              phase === "idle" ||
              phase === "revoked",
            15_000
          );
          if (get()._auth_phase === "waiting_password") {
            const password = __WITH_ANDROID__
              ? getAndroidAutoPassword()
              : StorageUtil.get<string>("baasAutoPassword");
            if (!password) {
              throw new Error("The managed backend Key is unavailable");
            }
            await get().submitPassword(password);
          }
          if (get()._auth_phase !== "authenticated") {
            throw new Error(get()._auth_error || "Backend authentication failed");
          }
        }
        await connectDesiredChannels();
      } catch (error) {
        set((state) => ({
          ...state,
          _auth_phase: "idle",
          _auth_error: error instanceof Error ? error.message : String(error),
        }));
        throw error;
      } finally {
        transportSwitching = false;
      }
      void get().init();
    },
    connections: {},
    _receivedSnapshots: {},
    logStore: {},
    configStore: {},
    staticStore: {},
    eventStore: {},
    updateStore: {},
    statusStore: {},
    versionStore: {},
    pendingCallbacks: {},
    pendingStreamCallbacks: {},
    pendingBinaryCallbacks: {},
    pendingBinaryQueue: [],

    _all_data_initialized: false,
    _runtime_failure: null,
    _client_data_ready: false,
    _heartbeat_time: 0,
    _initiating: false,
    _auth_phase: "idle",
    _auth_error: null,
    _server_initialized: false,
    _server_verified: false,
    _pwd_epoch: 0,
    _control: null,
    _session: null,

    checkTauriUpdater: async (notify = false, visible = false) => {
      if (!__WITH_TAURI__ || tauriUpdaterChecking) return;
      tauriUpdaterChecking = true;
      set((state) => ({
        versionStore: {
          ...state.versionStore,
          tauri: { ...state.versionStore.tauri, checking: true, error: null },
        },
      }));
      try {
        if (await isTauriNoUpdateEnabled()) {
          tauriUpdaterNotifiedVersion = null;
          set((state) => ({
            versionStore: {
              ...state.versionStore,
              tauri: {
                currentVersion: state.versionStore.tauri?.currentVersion ?? __APP_VERSION__,
                checking: false,
                disabled: true,
                updateAvailable: false,
              },
            },
          }));
          if (visible) toast.info(t("update.tauriDisabled"));
          return;
        }
        const [{ invoke }, { getVersion }] = await Promise.all([
          import("@/shared/TauriInvoke"),
          import("@tauri-apps/api/app"),
        ]);
        const currentVersion = resolveClientVersion(
          await getVersion().catch(() => __APP_VERSION__)
        );
        const update = await invoke<ClientUpdateReport>("tauri_client_check_update", {
          request: { currentVersion },
        });
        const missingPackage =
          update.androidPackageAvailable === false &&
          update.version !== null &&
          compareReleaseVersions(update.version, currentVersion) > 0;
        set((state) => ({
          versionStore: {
            ...state.versionStore,
            tauri: { ...update, checking: false, currentVersion, missingPackage, error: null },
          },
        }));

        if (update.updateAvailable && update.version) {
          // Android presents its own single actionable notification once the UI is ready.
          if (!__WITH_ANDROID__ && notify && (visible || tauriUpdaterNotifiedVersion !== update.version)) {
            toast.info(t("update.tauriAvailable"), { description: update.version });
            tauriUpdaterNotifiedVersion = update.version;
          }
        } else {
          tauriUpdaterNotifiedVersion = null;
          if (visible) {
            if (missingPackage) toast.info(t("update.androidPackageUnavailable"));
            else toast.success(t("update.tauriUpToDate"));
          }
        }
      } catch (error) {
        const message = error instanceof Error ? error.message : String(error);
        set((state) => ({
          versionStore: {
            ...state.versionStore,
            tauri: {
              ...state.versionStore.tauri,
              checking: false,
              disabled: false,
              updateAvailable: false,
              lastChecked: Date.now(),
              error: message,
            },
          },
        }));
        if (visible) toast.error(t("update.tauriFailed"), { description: message });
      } finally {
        tauriUpdaterChecking = false;
      }
    },

    startTauriUpdaterPolling: () => {
      if (!__WITH_TAURI__ || tauriUpdaterPollTimer) return;
      const check = () => {
        void get().checkTauriUpdater(!__WITH_ANDROID__, false);
      };
      tauriUpdaterPollTimer = setInterval(check, UPDATE_CHECK_INTERVAL_MS);
      check();
    },

    startAuthFlow: async (backendReady = false) => {
      if (transportSwitching) return;
      const authGeneration = transportGeneration;
      const transportMode = await configuredTransportMode();
      if (transportSwitching || authGeneration !== transportGeneration) return;
      if (transportMode !== "websocket") {
        if (get()._auth_phase === "authenticated") return;
        set((state) => ({
          ...state,
          ...resetConnectionStores(),
          transportMode,
          _auth_phase: "control_connecting",
          _auth_error: null,
          _server_initialized: true,
          _server_verified: true,
          _control: null,
          _session: null,
        }));
        try {
          // Setup already waited for the managed process (including its pipe
          // listener). Recovery paths still explicitly start a new backend.
          if (!backendReady) await startManagedBackendTransport(transportMode);
          if (transportSwitching || authGeneration !== transportGeneration) return;
          activeWebSocketBase = null;
          set((state) => ({ ...state, _auth_phase: "authenticated" }));
        } catch (error) {
          if (transportSwitching || authGeneration !== transportGeneration) return;
          set((state) => ({
            ...state,
            _auth_phase: "idle",
            _auth_error: error instanceof Error ? error.message : String(error),
          }));
        }
        return;
      }

      const phase = get()._auth_phase;
      if (
        get()._control ||
        phase === "control_connecting" ||
        phase === "server_verified" ||
        phase === "waiting_password" ||
        phase === "resuming" ||
        phase === "initializing" ||
        phase === "authenticating" ||
        phase === "authenticated"
      ) {
        return;
      }

      set((state) => ({
        ...state,
        transportMode: "websocket",
        _auth_phase: "control_connecting",
        _auth_error: phase === "revoked" ? state._auth_error : null,
        _server_verified: false,
      }));

      try {
        const control = await ControlConnection.open(`${resolveBase()}/ws/control`);
        if (
          transportSwitching ||
          authGeneration !== transportGeneration ||
          get().transportMode !== "websocket"
        ) {
          control.close();
          return;
        }
        control.onSecureMessage = (payload) => {
          if (authGeneration !== transportGeneration || get()._control !== control) return;
          if (payload.type === "heartbeat") {
            set((state) => ({ ...state, _heartbeat_time: payload.timestamp }));
            return;
          }
          if (payload.type === "auth_revoked") {
            const activeControl = get()._control;
            invalidateTransportGeneration();
            activeControl?.close();
            Object.values(get().connections).forEach((connection) => connection?.close());
            set((state) => ({
              ...state,
              ...resetDataStores(),
              _auth_phase: "revoked",
              _auth_error:
                payload.reason === "password_reset" ? t("auth.keyReset") : t("auth.keyChanged"),
              _server_initialized: true,
              _server_verified: false,
              _pwd_epoch: Number(payload.pwd_epoch ?? 0),
              _control: null,
              _session: null,
            }));
          }
        };

        const controlGeneration = authGeneration;
        control.onClose = () => {
          if (get()._control !== control) return;
          if (controlGeneration !== transportGeneration) return;
          if (get()._auth_phase === "authenticated") {
            set((state) => ({
              ...state,
              _auth_phase: "idle",
              _auth_error: "Control connection closed. Reconnecting.",
              _server_initialized: true,
              _server_verified: false,
              _control: null,
              _session: null,
            }));
            void requestTransportRecovery(true);
          } else {
            set((state) => ({
              ...state,
              _auth_phase: "idle",
              _control: null,
            }));
          }
        };

        control.onError = (event) => {
          console.error("[control] socket error", event);
        };

        set((state) => ({
          ...state,
          _control: control,
          _server_initialized: control.initialized,
          _server_verified: true,
          _pwd_epoch: control.pwdEpoch,
          _auth_phase: "server_verified",
        }));

        if (control.initialized) {
          set((state) => ({ ...state, _auth_phase: "resuming", _auth_error: null }));
          const session = await control.resumeWithCookie();
          if (
            transportSwitching ||
            authGeneration !== transportGeneration ||
            get().transportMode !== "websocket"
          ) {
            control.close();
            return;
          }
          if (session) {
            set((state) => ({
              ...state,
              ...resetConnectionStores(),
              _auth_phase: "authenticated",
              _auth_error: null,
              _server_initialized: true,
              _server_verified: true,
              _pwd_epoch: session.pwdEpoch,
              _control: control,
              _session: session,
            }));
            return;
          }
        }

        set((state) => ({ ...state, _auth_phase: "waiting_password" }));
      } catch (error) {
        if (transportSwitching || authGeneration !== transportGeneration) return;
        console.error("[control] failed to connect", error);
        set((state) => ({
          ...state,
          _auth_phase: "idle",
          _auth_error: error instanceof Error ? error.message : "Failed to verify server identity.",
          _control: null,
          _server_verified: false,
        }));
      }
    },

    submitPassword: async (password: string) => {
      if (get().transportMode !== "websocket") return;
      const secret = password.trim();
      if (!secret) {
        set((state) => ({
          ...state,
          _auth_error: t("auth.keyRequired"),
        }));
        return;
      }

      let control = get()._control;
      if (!control) {
        await get().startAuthFlow();
        control = get()._control;
      }
      if (!control) {
        throw new Error("Control connection is not ready");
      }

      set((state) => ({
        ...state,
        _auth_phase: control.initialized ? "authenticating" : "initializing",
        _auth_error: null,
      }));

      try {
        const session = await control.authenticate(secret);
        try {
          await rememberControlSession(resolveHttpBase(), session);
        } catch (rememberError) {
          console.warn("[control] failed to persist remembered session", rememberError);
        }
        set((state) => ({
          ...state,
          ...resetConnectionStores(),
          _auth_phase: "authenticated",
          _auth_error: null,
          _server_initialized: true,
          _server_verified: true,
          _pwd_epoch: session.pwdEpoch,
          _control: control,
          _session: session,
        }));
        if (transportOutageAnnounced) void requestTransportRecovery(false);
      } catch (error) {
        console.error("[control] authentication failed", error);
        control.close();
        set((state) => ({
          ...state,
          ...resetDataStores(),
          _auth_phase: "idle",
          _auth_error: error instanceof Error ? error.message : "Authentication failed.",
          _server_verified: false,
          _control: null,
          _session: null,
        }));
      }
    },

    resetKey: async (newKey: string) => {
      const state = get();
      if (
        __WITH_TAURI__ ||
        __WITH_ANDROID__ ||
        state.transportMode !== "websocket" ||
        state._auth_phase !== "authenticated" ||
        !state._control ||
        !state._session
      ) {
        throw new Error("An authenticated WebUI session is required to reset the Key");
      }
      if (!newKey.trim()) throw new Error("A new Key is required");
      // Older services accept a change but cannot acknowledge it. Never mutate
      // their Key while presenting an unconfirmed failure to the user.
      const controller = new AbortController();
      const timeout = setTimeout(() => controller.abort(), 5_000);
      try {
        const response = await fetch(`${resolveHttpBase()}/health`, {
          cache: "no-store",
          signal: controller.signal,
        });
        if (!response.ok) throw new Error("The backend could not confirm Key reset support");
        const health = await response.json();
        if (health?.auth?.key_reset_supported !== true) {
          throw new Error(t("auth.resetKeyUnsupported"));
        }
      } finally {
        clearTimeout(timeout);
      }
      if (
        get()._auth_phase !== "authenticated" ||
        get()._control !== state._control ||
        get()._session !== state._session
      ) {
        throw new Error("The authenticated session changed before resetting the Key");
      }
      await state._control.resetKey(newKey);
    },

    connect: async (name: WsName) => {
      if (!name.startsWith("remote-")) desiredConnectionNames.add(name);
      if (get().connections[name]) return;
      const pendingOpen = connectionOpenPromises.get(name);
      if (pendingOpen) return pendingOpen;

      const opening = (async () => {
        const connectionGeneration = transportGeneration;
        const session = get()._session;
        const transportMode = get().transportMode;
        let statusSource = 0;
        const statusSnapshotWatermarks = new Map<string, number>();
        if (transportMode === "websocket" && !session) {
          throw new Error("No authenticated session is available");
        }
        const channel = (name.startsWith("remote-") ? "remote" : name) as BackendChannelName;
        console.info(`[transport] opening ${transportMode} channel=${channel} name=${name}`);
        const logBatch = createLogBatch((entries) => {
          if (connectionGeneration !== transportGeneration) return;
          const groups = groupLogEntries(entries);
          if (name === "provider") archiveTasks?.(entries);
          set((state) => ({ logStore: appendLogGroups(state.logStore, groups) }));
          appendGlobalLogs(groups.global ?? []);
        });

        const resourceCallBack: WsCallBackDict = {
          config: (message: WsMessageItem) => {
            if (!isUserProfileId(message.resource_id)) return;
            set((state) => ({
              configStore: {
                ...state.configStore,
                [message.resource_id!]: message.data,
              },
            }));
          },
          event: (message: WsMessageItem) => {
            if (!isUserProfileId(message.resource_id)) return;
            set((state) => ({
              eventStore: {
                ...state.eventStore,
                [message.resource_id!]: message.data,
              },
            }));
          },
          static: (message: WsMessageItem) => {
            set(() => ({
              staticStore: message.data,
            }));
          },
          setup_toml: (message: WsMessageItem) => {
            set(() => ({
              updateStore: publicUpdateSettings(message.data ?? {}),
            }));
          },
        };

        const callbackDict: WsCallBackDict = {
          "config_list": (message: WsMessageItem) => {
            if (!Array.isArray(message.data)) return;
            const ids = [...new Set<string>(message.data.filter(isUserProfileId))];
            flushPendingLogBatches();
            set((state): Partial<WebSocketState> => {
              const config_added = Object.fromEntries(
                ids.filter((id: string) => !(id in state.configStore)).map((id: string) => [id, {}])
              );

              const event_added = Object.fromEntries(
                ids.filter((id: string) => !(id in state.eventStore)).map((id: string) => [id, []])
              );

              const log_added: { [key: string]: LogItem[] } = Object.fromEntries(
                ids
                  .filter((id) => !(`config:${id}` in state.logStore))
                  .map((id): [string, LogItem[]] => [`config:${id}`, []])
              );

              const status_added = Object.fromEntries(
                ids
                  .filter((id) => !(id in state.statusStore))
                  .map((id): [string, StatusItem] => [
                    id,
                    {
                      running: false,
                      config_id: id,
                      current_task: null,
                      waiting_tasks: [],
                      timestamp: 0,
                    },
                  ])
              );

              const config_kept = Object.fromEntries(
                Object.entries(state.configStore).filter(([id]) => ids.includes(id))
              );
              const event_kept = Object.fromEntries(
                Object.entries(state.eventStore).filter(([id]) => ids.includes(id))
              );
              const log_kept = Object.fromEntries(
                Object.entries(state.logStore).filter(([key]) => {
                  // Keep provider-owned scopes such as global logs while pruning removed config scopes.
                  if (!key.startsWith("config:")) return true;
                  return ids.some((id: string) => key === `config:${id}`);
                })
              );
              const status_kept = Object.fromEntries(
                Object.entries(state.statusStore).filter(([id]) => ids.includes(id))
              );

              return {
                _receivedSnapshots: { ...state._receivedSnapshots, config_list: true },
                configStore: { ...config_kept, ...config_added },
                eventStore: { ...event_kept, ...event_added },
                logStore: { ...log_kept, ...log_added },
                statusStore: { ...status_kept, ...status_added },
              };
            });
          },

          "snapshot": (message: WsMessageItem) => {
            if (connectionGeneration !== transportGeneration) return;
            if (
              ["config", "event"].includes(message.resource ?? "") &&
              !isUserProfileId(message.resource_id)
            )
              return;
            resourceCallBack[message.resource!]?.(message);
            set((state) => ({
              _receivedSnapshots: {
                ...state._receivedSnapshots,
                [`${message.resource}:${message.resource_id ?? ""}`]: true,
              },
            }));
          },

          "logs_full": (message: WsMessageItem) => {
            if (connectionGeneration !== transportGeneration) return;
            // A new snapshot supersedes any rows buffered from the previous snapshot.
            logBatch.clear();
            const scopes = message.scopes ?? [];
            if (name === "provider") archiveTasks?.(message.entries ?? [], true);
            const logSnapshot: { [key: string]: LogItem[] } = {
              ...Object.fromEntries(scopes.map((id) => [id, []])),
              ...groupLogEntries(message.entries ?? []),
            };
            appendGlobalLogs(logSnapshot.global ?? []);
            set((state) => ({
              logStore: {
                ...state.logStore,
                ...logSnapshot,
              },
            }));
          },

          "log": (message: WsMessageItem) => {
            if (connectionGeneration !== transportGeneration) return;
            logBatch.push(message.entry!);
          },

          "status": (message: WsMessageItem) => {
            const data = message.status;
            if (typeof data === "string" || !data) return;
            if (
              __WITH_TAURI__ &&
              !__WITH_ANDROID__ &&
              name === "provider" &&
              isPlainObject(data.runtime_initialization)
            ) {
              const runtime = data.runtime_initialization;
              if (["initializing", "failed", "ready"].includes(runtime.status)) {
                set({
                  _all_data_initialized: runtime.status === "ready",
                  _runtime_failure:
                    runtime.status === "failed"
                      ? {
                          stage: typeof runtime.stage === "string" ? runtime.stage : "runtime",
                          message: typeof runtime.message === "string" ? runtime.message : "",
                          log_path:
                            typeof runtime.log_path === "string" ? runtime.log_path : undefined,
                        }
                      : null,
                });
              }
            } else if ("is_all_data_initialized" in data) {
              set({ _all_data_initialized: data.is_all_data_initialized === true });
            } else if ("version" in data) {
              const version = (data as any).version;
              set((state) => ({
                versionStore: {
                  ...state.versionStore,
                  local: version.local,
                  remote: version.remote,
                  updateAvailable: version.update_available,
                  channel: version.channel,
                  method: version.method,
                  branch: version.branch,
                  error: version.error ?? null,
                },
              }));
            } else {
              const firstKey = Object.keys(data)[0];
              if (!firstKey) {
                set({ statusStore: {} });
                if (name === "provider") {
                  statusSnapshotWatermarks.clear();
                  publishScriptStatus({ source: statusSource, kind: "snapshot", statuses: {} });
                }
              } else if (isPlainObject(data[firstKey]) && "config_id" in data[firstKey]) {
                set((state) => {
                  const statusStore = { ...state.statusStore };
                  Object.keys(data).forEach((key) => {
                    statusStore[key] = mergeExecutionStatus(
                      statusStore[key],
                      data[key] as StatusItem
                    );
                  });
                  return { statusStore };
                });
                if (name === "provider") {
                  const statuses = Object.fromEntries(
                    Object.keys(data).map((key) => {
                      const timestamp = statusTimestamp(data[key] as StatusItem);
                      if (timestamp !== null) statusSnapshotWatermarks.set(key, timestamp);
                      return [key, get().statusStore[key]];
                    })
                  );
                  publishScriptStatus({ source: statusSource, kind: "snapshot", statuses });
                }
              } else if (typeof data.config_id === "string" && isPlainObject(data.status)) {
                if (
                  isReplayedStatus(
                    data.status as StatusItem,
                    get().statusStore[data.config_id],
                    statusSnapshotWatermarks.get(data.config_id)
                  )
                )
                  return;
                set((state) => ({
                  statusStore: {
                    ...state.statusStore,
                    [data.config_id]: mergeExecutionStatus(
                      state.statusStore[data.config_id],
                      (data as WrappedStatusItem).status
                    ),
                  },
                }));
                if (name === "provider")
                  publishScriptStatus({
                    source: statusSource,
                    kind: "update",
                    statuses: { [data.config_id]: get().statusStore[data.config_id] },
                  });
              }
            }
          },

          "command_response": (message: WsMessageItem) => {
            const { timestamp, command, data, status, error } = message;
            const streamCallback = get().pendingStreamCallbacks[timestamp!];
            if (streamCallback) {
              streamCallback({ command, data, status, error });
              if (data?.done || status === "error") {
                delete get().pendingStreamCallbacks[timestamp!];
              }
              return;
            }
            const callback = get().pendingCallbacks[timestamp!];
            if (callback) {
              if (data?.binary) {
                get().pendingBinaryCallbacks[timestamp!] = (binary: ArrayBuffer) => {
                  callback({ command, data, status, error, binary });
                  delete get().pendingCallbacks[timestamp!];
                };
                get().pendingBinaryQueue.push(timestamp!);
                return;
              }
              callback({ command, data, status, error });
              delete get().pendingCallbacks[timestamp!];
            } else {
              console.warn("Missing callback for backend command", command, timestamp);
            }
          },

          "patch": (message: WsMessageItem) => {
            const ops = message.ops;
            const resource = message.resource;
            if (resource === "gui") return;
            const resourceId = message.resource_id ?? null;
            if (!resourceId || !Array.isArray(ops)) return;
            if (["config", "event"].includes(resource ?? "") && !isUserProfileId(resourceId))
              return;

            ops.forEach((op) => {
              const membershipChange =
                ["config", "event"].includes(resource ?? "") && (op.path === "" || op.path === "/");
              if (membershipChange && op.op === "add") {
                get().send("sync", { type: "list" });
                get().send("sync", { type: "pull", resource: "config", resource_id: resourceId });
                get().send("sync", { type: "pull", resource: "event", resource_id: resourceId });
                // The add notification may only contain {}. The pulled snapshot
                // owns the new document and can arrive synchronously above.
                return;
              }
              if (membershipChange && op.op === "remove") {
                get().send("sync", { type: "list" });
              } else if (
                resource === "setup_toml" &&
                ["/mirrorcCdk", "/mirrorc_cdk"].includes(op.path)
              ) {
                get().patch(`${resourceId}::setup_toml/mirrorcCdkConfigured`, Boolean(op.value));
              } else if (
                resource === "setup_toml" &&
                (op.path === "/" || op.path === "") &&
                isPlainObject(op.value)
              ) {
                set({ updateStore: publicUpdateSettings(op.value) });
              } else {
                const path = `${resourceId}::${resource}${op.path}`;
                get().patch(path, op.value);
              }
            });
          },

          "patch_ack": (message: WsMessageItem) => {
            const timestamp = Number(message.timestamp);
            const pending = pendingSyncPatches.get(timestamp);
            if (
              !pending ||
              message.resource !== pending.resource ||
              message.resource_id !== pending.resourceId
            )
              return;
            pendingSyncPatches.delete(timestamp);
            const callback = get().pendingCallbacks[timestamp];
            if (callback) {
              delete get().pendingCallbacks[timestamp];
              // A retry may now contain only the independent part of the write.
              if (!pending.acknowledgementInvalidated) callback();
            }
          },

          "patch_conflict": (message: WsMessageItem) => {
            const requestTimestamp = Number(message.request_timestamp);
            let pending = pendingSyncPatches.get(requestTimestamp);
            if (
              !pending ||
              message.resource !== pending.resource ||
              message.resource_id !== pending.resourceId
            )
              return;
            resourceCallBack[message.resource!]?.(message);
            // Snapshot subscribers may synchronously issue a newer edit.
            pending = pendingSyncPatches.get(requestTimestamp);
            if (!pending) return;

            const callback = get().pendingCallbacks[requestTimestamp];
            pendingSyncPatches.delete(requestTimestamp);
            delete get().pendingCallbacks[requestTimestamp];

            if (pending.retries >= MAX_SYNC_PATCH_RETRIES) {
              appendGlobalLog({
                level: "error",
                message: `Sync patch retry limit reached for ${pending.resource}:${pending.resourceId}`,
              } as any);
              return;
            }

            const retryTimestamp = commandTimestamp(
              Math.max(getTimestampMs(), Math.ceil(Number(message.timestamp) || 0)),
              get()
            );

            pendingSyncPatches.set(retryTimestamp, {
              ...pending,
              retries: pending.retries + 1,
            });
            if (callback) get().pendingCallbacks[retryTimestamp] = callback;
            get().send("sync", {
              type: "patch",
              resource_id: pending.resourceId,
              resource: pending.resource,
              timestamp: retryTimestamp,
              ops: pending.ops,
            });
          },
        };

        const ws = await openBackendChannel({
          mode: transportMode,
          channel,
          name,
          baseUrl: resolveBase(),
          session,
        });
        let connectionErrored = false;
        ws.onClose = () => {
          logBatch.flush();
          pendingLogBatches.delete(logBatch);
          set((state) => {
            if (state.connections[name] !== ws) return state;
            const next = { ...state.connections };
            delete next[name];
            return { connections: next };
          });
          if (connectionGeneration === transportGeneration && desiredConnectionNames.has(name)) {
            void requestTransportRecovery(connectionErrored);
          }
        };
        ws.onError = (event) => {
          connectionErrored = true;
          console.error("Socket error:", event);
        };
        pendingLogBatches.add(logBatch);
        try {
          // A restarted backend may publish no sessions. Register the in-flight
          // open before notifying subscribers, and never clear a newer generation.
          if (name === "provider" && connectionGeneration === transportGeneration) {
            statusSource = beginScriptStatusSource();
            set({ statusStore: {} });
          }
          await ws.connect((message: any) => {
            if (connectionGeneration !== transportGeneration) return;
            if (message instanceof ArrayBuffer) {
              const timestamp = get().pendingBinaryQueue.shift();
              if (timestamp !== undefined) {
                const callback = get().pendingBinaryCallbacks[timestamp];
                if (callback) {
                  callback(message);
                  delete get().pendingBinaryCallbacks[timestamp];
                }
              }
              return;
            }
            callbackDict[message.type]?.(message as WsMessageItem);
          });
        } catch (error) {
          logBatch.flush();
          pendingLogBatches.delete(logBatch);
          throw error;
        }
        if (connectionGeneration !== transportGeneration) {
          await ws.close();
          return;
        }
        console.info(`[transport] opened ${transportMode} channel=${channel} name=${name}`);

        set((state) => ({
          connections: {
            ...state.connections,
            [name]: ws,
          },
        }));
      })();
      connectionOpenPromises.set(name, opening);
      try {
        await opening;
      } finally {
        if (connectionOpenPromises.get(name) === opening) {
          connectionOpenPromises.delete(name);
        }
      }
    },

    connectRemote: async (): Promise<BackendConnection> => {
      const session = get()._session;
      const transportMode = get().transportMode;
      if (transportMode === "websocket" && !session) {
        throw new Error("No authenticated session is available");
      }
      const unique = randomUUID();
      const name = `remote-${unique}` as `remote-${string}`;
      const ws = await openBackendChannel({
        mode: transportMode,
        channel: "remote",
        name,
        baseUrl: resolveBase(),
        session,
      });

      ws.hookClose = () => {
        set((state) => {
          const next = { ...state.connections };
          delete next[name];
          return { connections: next };
        });
      };

      set((state) => ({
        connections: {
          ...state.connections,
          [name]: ws,
        },
      }));

      return ws;
    },

    disconnect: (name: WsName) => {
      flushPendingLogBatches();
      desiredConnectionNames.delete(name);
      const conn = get().connections[name];
      if (conn) {
        conn.close();
        set((state) => {
          const next = { ...state.connections };
          delete next[name];
          return { connections: next };
        });
      }
    },

    recoverTransport: () => requestTransportRecovery(true),

    send: (name: WsName, data: any) => {
      const conn = get().connections[name];
      conn?.sendJson(data);
    },

    init: async () => {
      if (transportSwitching) return;
      if (
        get()._initiating ||
        (get()._client_data_ready && (__WITH_ANDROID__ || get()._all_data_initialized)) ||
        get()._runtime_failure
      ) {
        return;
      }
      if (get()._auth_phase !== "authenticated") return;
      const initializationGeneration = transportGeneration;
      const isCurrent = () =>
        initializationGeneration === transportGeneration &&
        !transportSwitching &&
        get()._auth_phase === "authenticated";
      const waitForInitialization = async <T>(
        selector: (state: WebSocketState) => T,
        predicate: (value: T) => boolean,
        resource = "backend data"
      ) => {
        try {
          await waitFor(
            get,
            api.subscribe,
            (state: WebSocketState) => ({
              current: isCurrent() && !state._runtime_failure,
              value: selector(state),
            }),
            ({ current, value }: { current: boolean; value: T }) => !current || predicate(value),
            __WITH_TAURI__ || __WITH_ANDROID__ ? 90_000 : Infinity
          );
        } catch {
          if (!__WITH_ANDROID__) throw new Error(t("installer.runtimeTimeout", { resource }));
          throw new Error(
            `Timed out while loading Android ${resource}; retry setup and inspect the startup log`
          );
        }
        const failure = get()._runtime_failure;
        if (failure) throw new Error(failure.message);
      };

      set((state) => ({
        ...state,
        _initiating: true,
        ...(__WITH_ANDROID__ ? { _auth_error: null } : {}),
      }));
      const initializationStarted = performance.now();
      console.info(`[transport] initializing data over ${get().transportMode}`);

      try {
        await StorageUtil.init();
        if (!isCurrent()) return;
        await Promise.all([
          connectWithRetry("provider", 1000, initializationGeneration),
          connectWithRetry("sync", 1000, initializationGeneration),
          connectWithRetry("trigger", 1000, initializationGeneration),
        ]);
        if (!isCurrent()) return;

        // These snapshots are independent. Queue them together instead of
        // paying an extra IPC/network round trip for every resource.
        get().send("sync", { type: "pull", resource: "static" });
        get().send("sync", { type: "pull", resource: "setup_toml", resource_id: "global" });
        get().send("sync", { type: "list" });
        await waitForInitialization(
          (state: WebSocketState) => Object.keys(state.staticStore).length,
          (length) => length > 0,
          "static configuration"
        );
        if (!isCurrent()) return;

        await waitForInitialization(
          (state: WebSocketState) => Object.keys(state.updateStore).length,
          (length) => length > 0,
          "update configuration"
        );
        if (!isCurrent()) return;

        await waitForInitialization(
          (state: WebSocketState) => state._receivedSnapshots.config_list === true,
          (received) => received,
          "profile list"
        );
        if (!isCurrent()) return;

        Object.keys(get().configStore).forEach((key: string) => {
          get().send("sync", { type: "pull", resource: "config", resource_id: key });
        });

        Object.keys(get().configStore).forEach((key: string) => {
          get().send("sync", { type: "pull", resource: "event", resource_id: key });
        });

        await waitForInitialization(
          (state: WebSocketState) =>
            Object.keys(state.configStore).every(
              (id) =>
                state._receivedSnapshots[`config:${id}`] === true &&
                state._receivedSnapshots[`event:${id}`] === true
            ),
          (ready) => ready,
          "profile documents"
        );
        if (!isCurrent()) return;
        const skipBackendUpdater = await isTauriNoUpdateEnabled();
        if (!isCurrent()) return;
        if (skipBackendUpdater && __WITH_ANDROID__) {
          set((state) => ({
            ...state,
            versionStore: {
              ...state.versionStore,
              local: "android-bundled",
              remote: "android-bundled",
              updateAvailable: false,
              channel: state.updateStore?.channel ?? "stable",
              method: "disabled",
              lastChecked: Date.now(),
            },
          }));
        } else if (__WITH_ANDROID__) {
          set((state) => ({
            ...state,
            versionStore: {
              ...state.versionStore,
              updateAvailable: false,
              channel: state.updateStore?.channel ?? "stable",
              method: "startup",
              checking: false,
            },
          }));
          // The startup coordinator owns the Android check/apply/restart
          // sequence before the home page can become visible.
        } else if (skipBackendUpdater) {
          let local: string | null = null;
          try {
            const { invoke } = await import("@/shared/TauriInvoke");
            const startup = await invoke<any>("updater_get_startup_state");
            const general = startup?.config?.general ?? {};
            local =
              general.current_baas_sha ??
              general.currentBaasSha ??
              general.current_baas_version ??
              null;
          } catch (error) {
            appendGlobalLog({
              level: "warning",
              message: `Failed to read the local backend version: ${
                error instanceof Error ? error.message : String(error)
              }`,
            } as any);
          }
          if (!isCurrent()) return;
          set((state) => ({
            ...state,
            versionStore: {
              ...state.versionStore,
              local,
              remote: null,
              updateAvailable: false,
              channel: state.updateStore?.channel ?? "stable",
              method: "disabled",
              checking: false,
              lastChecked: Date.now(),
            },
          }));
        } else {
          // An external version check must not gate an already usable local
          // service. The version store is populated by the poller on arrival.
          startBackendUpdaterPolling();
        }

        if (!__WITH_ANDROID__) {
          await waitForInitialization(
            (state: WebSocketState) => state._all_data_initialized,
            (status) => status
          );
        }
        if (!isCurrent()) return;
        if (__WITH_TAURI__ && !__WITH_ANDROID__) {
          startConfiguredSchedulers(get());
        }
        set({ _client_data_ready: true });
        console.info(
          `[transport] data ready mode=${get().transportMode} duration_ms=${(performance.now() - initializationStarted).toFixed(1)}`
        );
      } catch (error) {
        if (!isCurrent()) return;
        if (!__WITH_TAURI__ && !__WITH_ANDROID__) throw error;
        const detail = error instanceof Error ? error.message : String(error);
        appendGlobalLog({ level: "error", message: detail } as any);
        if (__WITH_ANDROID__) set({ _auth_error: detail });
        else if (!get()._runtime_failure)
          set({ _runtime_failure: { stage: "runtime", message: detail } });
      } finally {
        if (initializationGeneration === transportGeneration) set({ _initiating: false });
      }
    },

    patch: (path: string, patch: any) => {
      const [resourceId, scopeRaw] = path.split("::");
      const [scope, ...keys] = scopeRaw.split("/");

      set((state: WebSocketState) => {
        let storeKey: keyof WebSocketState;
        switch (scope) {
          case "config":
            storeKey = "configStore";
            break;
          case "event":
            storeKey = "eventStore";
            break;
          case "setup_toml":
            storeKey = "updateStore";
            break;
          default:
            throw new Error(`Unknown resource scope: ${scope}`);
        }

        const store = state[storeKey] as Record<string, any>;
        const prev = store?.[resourceId] ?? {};

        if (!(keys[0] in prev) && patch === undefined) {
          return state;
        }

        const base = applyResourcePatch(prev, keys, patch);

        if (resourceId === "global") {
          return {
            [storeKey]: {
              ...store,
              ...base,
            },
          };
        }

        return {
          [storeKey]: {
            ...store,
            [resourceId]: base,
          },
        };
      });
    },

    modify: (path: string, patch: any, showToast = false, onAcknowledged?: () => void) => {
      const [resourceId, scope] = path.split("::");
      const timestamp = commandTimestamp(getTimestampMs(), get());
      const ops = isPlainObject(patch)
        ? Object.entries(patch).map(([key, value]) => ({
            op: "replace",
            path: `/${key}`,
            value,
          }))
        : [
            {
              op: "replace",
              path: "/",
              value: patch,
            },
          ];

      // Record newer intent directly in live requests, including requests whose
      // conflict response has not arrived yet. No completed-write history is kept.
      for (const [id, previous] of pendingSyncPatches) {
        if (
          previous.resource !== scope ||
          previous.resourceId !== resourceId ||
          previous.sequence >= timestamp
        )
          continue;
        const remaining = remainingSyncOperations(previous.ops, ops);
        if (remaining.length)
          pendingSyncPatches.set(id, {
            ...previous,
            ops: remaining,
            acknowledgementInvalidated:
              previous.acknowledgementInvalidated || remaining.length !== previous.ops.length,
          });
        else {
          pendingSyncPatches.delete(id);
          delete get().pendingCallbacks[id];
        }
      }

      const acknowledged =
        !showToast && onAcknowledged
          ? onAcknowledged
          : () => {
              if (showToast) {
                toast.success(t("settings.updateSuccess"), {
                  description: t("description.settings.updateSuccess"),
                });
              }
              onAcknowledged?.();
            };
      get().pendingCallbacks[timestamp] = acknowledged;
      pendingSyncPatches.set(timestamp, {
        resource: scope,
        resourceId,
        ops,
        retries: 0,
        sequence: timestamp,
      });

      const cancel = () => {
        // A conflict can move the same callback to a newer request ID.
        for (const [id, callback] of Object.entries(get().pendingCallbacks)) {
          if (callback !== acknowledged) continue;
          pendingSyncPatches.delete(Number(id));
          delete get().pendingCallbacks[Number(id)];
        }
      };
      try {
        get().send("sync", {
          type: "patch",
          resource_id: resourceId,
          resource: scope,
          timestamp,
          ops,
        });
      } catch (error) {
        cancel();
        throw error;
      }
      return cancel;
    },

    trigger: (payload, callback, options) => {
      const timestamp = commandTimestamp(payload.timestamp, get());
      const cancelRestore =
        payload.command === "start_scheduler" && payload.config_id
          ? trackSchedulerStart(payload.config_id, options?.restoringIdleScheduler === true)
          : undefined;
      const stopConfigId = payload.command === "stop_scheduler" ? payload.config_id : undefined;
      const stoppedEntries = new Set<string>();
      if (stopConfigId || payload.command === "stop_all_tasks") {
        set((state) => {
          const statusStore = { ...state.statusStore };
          for (const [id, previous] of Object.entries(statusStore)) {
            if (!previous.running || (stopConfigId && id !== stopConfigId)) continue;
            stoppedEntries.add(id);
            statusStore[id] = { ...previous, _stopRequested: true, _stopRequestToken: timestamp };
          }
          return { statusStore };
        });
      }
      const restoreUnsentStops = () => {
        const corrections: Record<string, StatusItem> = {};
        set((state) => {
          const statusStore = { ...state.statusStore };
          for (const id of stoppedEntries) {
            if (statusStore[id]?._stopRequestToken === timestamp) {
              statusStore[id] = {
                ...statusStore[id],
                _stopRequested: false,
                _stopRequestToken: null,
              };
              corrections[id] = statusStore[id];
            }
          }
          return { statusStore };
        });
        for (const [id, status] of Object.entries(corrections))
          publishRejectedStopOutcome(id, status);
      };
      if (stopConfigId) {
        const statusAtRequest = get().statusStore[stopConfigId];
        get().pendingCallbacks[timestamp] = (response) => {
          if (response?.status === "error") restoreUnsentStops();
          if (
            statusAtRequest &&
            response?.command === "stop_scheduler" &&
            response.status === "ok" &&
            response.data?.status === "unknown-config" &&
            response.data.config_id === stopConfigId
          ) {
            // Older backends omit a stopped update for unknown sessions. A newer
            // provider update may precede this ACK on its separate channel.
            set((state) => {
              if (state.statusStore[stopConfigId] !== statusAtRequest) return state;
              const statusStore = { ...state.statusStore };
              delete statusStore[stopConfigId];
              return { statusStore };
            });
          }
          callback?.(response);
        };
      } else {
        // Even fire-and-forget commands receive an ACK. Reserve its ID until
        // then so that it cannot accidentally resolve another command's wait.
        get().pendingCallbacks[timestamp] = (response) => {
          if (response?.status === "error") restoreUnsentStops();
          if (response?.data?.status !== "started") cancelRestore?.();
          callback?.(response);
        };
      }
      const normalizedPayload = {
        ...payload,
        timestamp,
      };
      try {
        get().send("trigger", { type: "command", ...normalizedPayload });
      } catch (error) {
        cancelRestore?.();
        restoreUnsentStops();
        delete get().pendingCallbacks[timestamp];
        throw error;
      }
      return timestamp;
    },

    triggerStream: (payload, callback) => {
      const timestamp = commandTimestamp(payload.timestamp, get());
      get().pendingStreamCallbacks[timestamp] = callback ?? (() => {});
      const normalizedPayload = {
        ...payload,
        timestamp,
      };
      get().send("trigger", {
        type: "command",
        ...normalizedPayload,
      });
      return timestamp;
    },

    triggerBinary: (payload, binary, callback) => {
      const timestamp = commandTimestamp(payload.timestamp, get());
      const pendingCallback = callback ?? (() => {});
      get().pendingCallbacks[timestamp] = pendingCallback;
      const normalizedPayload = {
        ...payload,
        timestamp,
        payload: {
          ...payload.payload,
          binary: true,
        },
      };
      const conn = get().connections.trigger;
      void (async () => {
        try {
          if (!conn) throw new Error("Backend command channel is unavailable");
          const message = { type: "command", ...normalizedPayload };
          if (conn.sendJsonWithBytes) await conn.sendJsonWithBytes(message, binary);
          else {
            // WebSocket writes are synchronous: awaiting void would yield and
            // let another command enter before the ZIP bytes on this channel.
            const headerWrite = conn.sendJson(message);
            if (headerWrite !== undefined) await headerWrite;
            await conn.sendBytes(binary);
          }
        } catch (error) {
          if (get().pendingCallbacks[timestamp] === pendingCallback) {
            delete get().pendingCallbacks[timestamp];
            try {
              pendingCallback({ command: payload.command, status: "error", error: String(error) });
            } catch (callbackError) {
              console.error("Binary command failure callback failed", callbackError);
            }
          }
          // After the command header, Python is waiting for bytes. A failed
          // binary invoke must retire this channel before any other commands.
          try {
            await conn?.close();
          } catch (closeError) {
            console.warn("Failed to close the interrupted binary command channel", closeError);
          }
        }
      })();
      return timestamp;
    },
  }))
);

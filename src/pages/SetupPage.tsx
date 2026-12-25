import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@/shared/TauriInvoke";
import { listen } from "@tauri-apps/api/event";
import { ask } from "@tauri-apps/plugin-dialog";
import { exit } from "@tauri-apps/plugin-process";
import { CheckCircle2, Copy, Loader2, RotateCcw } from "lucide-react";
import { useAppTranslation } from "@/shared/useAppTranslation";
import { toast } from "sonner";

import StorageUtil from "@/shared/StorageManager";
import {
  IDLE_UPDATE_RESUME_KEY,
  isCheckedBackendUpdateTarget,
  isUpdateResumeStateForRoot,
  type UpdateResumeState,
} from "@/shared/IdleUpdateState";
import { isApplicationBackground } from "@/shared/SystemNotificationDelivery";
import { loadLocale } from "@/shared/I18nTranslator";
import {
  resetSetupConnection,
  markDesktopAutostartHandled,
  waitForNormal,
  useWebSocketStore,
} from "@/store/WebsocketStore";
import { copyBrowserText } from "@/shared/BrowserClipboard";
import {
  finishTerminalCapture,
  readSetupTerminalTranscript,
} from "@/shared/SetupTerminalTranscript";
import CButton from "@/components/ui/CButton.tsx";
import { Button } from "@/components/ui/Button";
import { Modal } from "@/components/ui/Modal.tsx";
import { Toaster } from "@/components/ui/Sonner";
import ConfigEditorModal from "@/components/updater/ConfigEditor.tsx";
import TermViewer from "@/components/updater/TermViewer.tsx";
import PathSelector from "@/components/updater/PathSelector";
import InstallerLayout from "@/components/updater/InstallerLayout";
import InstallPreflight from "@/components/updater/InstallPreflight";
import { TauriSelfUpdateProvider } from "@/context/TauriSelfUpdateProvider";
import { useSetUISettings, useUISetting } from "@/context/UISettingsProvider";
import { useTheme } from "@/context/ThemeProvider";
import { normalizeTransportMode } from "@/transport/factory";
import { shouldCancelInstallerFromEscape } from "@/shared/InstallerCancelShortcut";

interface UpdaterConfig {
  general?: {
    channel?: "stable" | "dev";
    mirrorc_cdk_configured?: boolean;
    no_update?: boolean;
    noUpdate?: boolean;
    transport?: "websocket" | "pipe" | "shm";
  };
  paths?: {
    baas_root_path?: string;
    baasRootPath?: string;
  };
}

interface StartupState {
  configPath: string;
  config: UpdaterConfig;
  defaultInstallPath: string;
  installPath: string;
  portable: boolean;
  baasRootExistsNonEmpty: boolean;
  legacyMigrationAvailable?: boolean;
  legacyMigrationPending?: LegacyAppearance | null;
}

interface LegacyAppearance {
  installPath: string;
  language?: string | null;
  theme?: string | null;
}

interface BackendReadyPayload {
  baseBackendAddr: string;
  baseBackendPort: number;
}

interface FailureInfo {
  step: string;
  message: string;
}

const authReadyPhases = new Set(["server_verified", "waiting_password", "authenticated"]);
const delay = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

const setupNoUpdate = (config: UpdaterConfig | null | undefined) =>
  Boolean(config?.general?.no_update ?? config?.general?.noUpdate ?? false);

const randomPassword = () => {
  if (globalThis.crypto?.randomUUID) {
    return `baas-${globalThis.crypto.randomUUID()}`;
  }
  return `baas-${Date.now()}-${Math.random().toString(16).slice(2)}`;
};

/** Renders the setup page component. */
const SetupPage = ({ onEnter }: { onEnter: () => void }) => {
  const [started, setStarted] = useState(false);
  const [settingModal, setSettingModal] = useState(false);
  const [config, setConfig] = useState<UpdaterConfig | null>(null);
  const [startupPending, setStartupPending] = useState(true);
  const [installPath, setInstallPath] = useState("");
  const [installDisplayPath, setInstallDisplayPath] = useState("");
  const [portable, setPortable] = useState(false);
  const [migrating, setMigrating] = useState(false);
  const [setupPhase, setSetupPhase] = useState(true);
  const [workflowFailure, setFailure] = useState<FailureInfo | null>(null);
  const [backendReady, setBackendReady] = useState<BackendReadyPayload | null>(null);
  const [entering, setEntering] = useState(false);
  const [sessionId, setSessionId] = useState<string | null>(null);
  const [terminalTranscript, setTerminalTranscript] = useState("");
  const [transcriptError, setTranscriptError] = useState<string | null>(null);
  const captureRef = useRef<{ sessionId?: string } | null>(null);
  const enteringRef = useRef(false);
  const setupCompletedRef = useRef(false);
  const resumingIdleUpdate = useRef(false);
  const resumingWindow = useRef(false);
  const abortingRef = useRef(false);
  const pendingWorkflowRef = useRef<{
    path: string;
    config: UpdaterConfig | null;
    migrate: boolean;
    resume?: UpdateResumeState;
  } | null>(null);
  const migrationAttemptRef = useRef<{ path: string; fallbackPath: string } | null>(null);
  const workflowStartedRef = useRef(false);
  const { t } = useAppTranslation();
  const runtimeFailure = useWebSocketStore((s) => s._runtime_failure);
  const runtimeReady = useWebSocketStore(
    (s) =>
      s._auth_phase === "authenticated" &&
      s._all_data_initialized &&
      s._client_data_ready &&
      !s._initiating
  );
  const failure =
    backendReady && runtimeFailure
      ? {
          step:
            runtimeFailure.stage === "ocr"
              ? t("installer.ocrFailed")
              : t("installer.runtimeFailed"),
          message: [runtimeFailure.message, runtimeFailure.log_path].filter(Boolean).join("\n"),
        }
      : workflowFailure;
  const canEnter = Boolean(backendReady && runtimeReady && !failure && !entering);
  const canRetryRuntime = Boolean(
    backendReady && (runtimeFailure || workflowFailure?.step === "runtime")
  );
  const { setTheme } = useTheme();
  const setUISettings = useSetUISettings();
  const autoEnterAfterInstall = useUISetting(
    (settings) => settings.autoEnterAfterInstall !== false
  );
  const transport = config?.general?.transport ?? normalizeTransportMode(undefined);

  const failureOpen = failure !== null;
  const failureLogs = [
    failure?.step,
    failure?.message,
    terminalTranscript,
    transcriptError ? t("installer.logReadFailed", { error: transcriptError }) : null,
  ]
    .filter(Boolean)
    .join("\n\n");

  useEffect(() => {
    return () => {
      pendingWorkflowRef.current = null;
      const capture = captureRef.current;
      captureRef.current = null;
      if (capture?.sessionId) finishTerminalCapture(capture.sessionId);
    };
  }, []);

  useEffect(() => {
    if (!failureOpen || !sessionId) return;
    let disposed = false;
    let timer: ReturnType<typeof setTimeout>;
    let revision = 0;

    async function refreshTranscript() {
      try {
        const snapshot = await readSetupTerminalTranscript(revision);
        if (disposed || snapshot.sessionId !== sessionId) return;
        setTranscriptError(null);
        if (snapshot.transcript) {
          revision = snapshot.transcript.revision;
          setTerminalTranscript(snapshot.transcript.text);
        }
      } catch (error) {
        if (!disposed) {
          setTranscriptError(error instanceof Error ? error.message : String(error));
        }
      } finally {
        // Parallel stages and backend startup can still produce output after a failure.
        if (!disposed) timer = setTimeout(refreshTranscript, 500);
      }
    }

    void refreshTranscript();
    return () => {
      disposed = true;
      clearTimeout(timer);
    };
  }, [failureOpen, sessionId]);

  useEffect(() => {
    if (!canEnter) return;
    if (resumingWindow.current || autoEnterAfterInstall) {
      onEnter();
      return;
    }
    if (!resumingIdleUpdate.current) return;

    // Returning to Home mounts the coordinator that restores the saved schedulers.
    let active = true;
    const continueInBackground = async () => {
      if ((await isApplicationBackground()) && active && resumingIdleUpdate.current) onEnter();
    };
    void continueInBackground();
    window.addEventListener("blur", continueInBackground);
    return () => {
      active = false;
      window.removeEventListener("blur", continueInBackground);
    };
  }, [autoEnterAfterInstall, canEnter, onEnter]);

  const showWorkflowFailure = useCallback((nextFailure: FailureInfo, preserveExisting = false) => {
    pendingWorkflowRef.current = null;
    workflowStartedRef.current = false;
    setFailure((current) => (preserveExisting ? (current ?? nextFailure) : nextFailure));
  }, []);

  const persistConfig = useCallback(
    async (path = installPath, nextConfig = config, cdk?: string) => {
      const updated = await invoke<UpdaterConfig>("updater_update_config", {
        request: {
          baasRootPath: path,
          channel: nextConfig?.general?.channel ?? "stable",
          ...(cdk === undefined
            ? {}
            : {
                mirrorcCdk: cdk,
                ...(cdk ? { backendUpdateSource: "mirrorc" } : {}),
              }),
          noUpdate: setupNoUpdate(nextConfig),
          transport: nextConfig?.general?.transport ?? normalizeTransportMode(undefined),
        },
      });
      setConfig(updated);
      return updated;
    },
    [config, installPath]
  );

  const startInstall = useCallback(
    async (
      path = installPath,
      nextConfig = config,
      migrate = false,
      resume?: UpdateResumeState
    ) => {
      const targetPath = path || installPath;
      abortingRef.current = false;
      workflowStartedRef.current = false;
      pendingWorkflowRef.current = { path: targetPath, config: nextConfig, migrate, resume };
      setSessionId(null);
      setTerminalTranscript("");
      setTranscriptError(null);
      setFailure(null);
      setBackendReady(null);
      setSetupPhase(false);
      setStarted(true);
    },
    [config, installPath]
  );

  const startWorkflowWhenTerminalReady = useCallback(async () => {
    if (workflowStartedRef.current || !pendingWorkflowRef.current) return;
    workflowStartedRef.current = true;
    const pendingWorkflow = pendingWorkflowRef.current;
    const { path, config: requestConfig, migrate, resume } = pendingWorkflow;
    try {
      let root = path;
      if (!migrate) {
        const saved = await persistConfig(path, requestConfig);
        root = saved.paths?.baas_root_path || saved.paths?.baasRootPath || path;
        // Only portable UI storage uses the relocatable marker. Native paths are absolute.
        StorageUtil.set("base_dir", portable ? "." : root);
      }
      const update =
        !resume?.updateStarted && isCheckedBackendUpdateTarget(resume?.update)
          ? resume.update
          : undefined;
      if (resume && update) {
        // Claim the checked download before invoking native setup. A reload can still restore
        // the schedulers without issuing another download for this pending update.
        await StorageUtil.setDurable(IDLE_UPDATE_RESUME_KEY, { ...resume, updateStarted: true });
      }
      if (abortingRef.current || pendingWorkflowRef.current !== pendingWorkflow) return;
      const capture: { sessionId?: string } = {};
      captureRef.current = capture;
      const session = await invoke<{ sessionId: string } | null>("updater_start_workflow", {
        request: {
          installPath: root,
          launch: true,
          legacyMigration: migrate,
          ...(resume ? { backendUpdate: update ?? { mode: "resume" } } : {}),
        },
      });
      if (!session?.sessionId) return;
      if (captureRef.current === capture) {
        capture.sessionId = session.sessionId;
        setSessionId(session.sessionId);
      } else {
        finishTerminalCapture(session.sessionId);
      }
    } catch (error) {
      if (abortingRef.current || pendingWorkflowRef.current !== pendingWorkflow) return;
      showWorkflowFailure({
        step: "start",
        message: error instanceof Error ? error.message : String(error),
      });
    } finally {
      if (pendingWorkflowRef.current === pendingWorkflow) pendingWorkflowRef.current = null;
    }
  }, [persistConfig, portable, showWorkflowFailure]);

  const ensureAutoPassword = (forceNew = false) => {
    let password = StorageUtil.get<string>("baasAutoPassword");
    if (!password || forceNew) {
      password = randomPassword();
      StorageUtil.set("baasAutoPassword", password);
    }
    return password;
  };

  const authenticateBackend = useCallback(
    async (payload: BackendReadyPayload, forceNewPassword = false) => {
      resetSetupConnection(payload);

      const password = ensureAutoPassword(forceNewPassword);
      const deadline = Date.now() + 30_000;
      let lastError: unknown = null;

      while (
        Date.now() < deadline &&
        !authReadyPhases.has(useWebSocketStore.getState()._auth_phase)
      ) {
        try {
          // Desktop workflows launch the configured native endpoint directly.
          // Android still uses its own embedded-runtime transport bootstrap.
          await useWebSocketStore.getState().startAuthFlow(!__WITH_ANDROID__);
          await waitForNormal(
            () => useWebSocketStore.getState()._auth_phase,
            (phase) => authReadyPhases.has(phase) || phase === "idle" || phase === "revoked",
            3_000
          );
        } catch (error) {
          lastError = error;
        }
        if (!authReadyPhases.has(useWebSocketStore.getState()._auth_phase)) {
          await delay(750);
        }
      }

      if (!authReadyPhases.has(useWebSocketStore.getState()._auth_phase)) {
        throw new Error(
          useWebSocketStore.getState()._auth_error ||
            (lastError instanceof Error ? lastError.message : t("installer.backendNotReady"))
        );
      }

      if (useWebSocketStore.getState()._auth_phase !== "authenticated") {
        await useWebSocketStore.getState().submitPassword(password);
        await waitForNormal(
          () => useWebSocketStore.getState()._auth_phase,
          (phase) => phase === "authenticated" || phase === "idle" || phase === "revoked",
          30_000
        );
      }

      if (useWebSocketStore.getState()._auth_phase !== "authenticated") {
        throw new Error(useWebSocketStore.getState()._auth_error ?? t("installer.autoLoginFailed"));
      }
    },
    [t]
  );

  const connectBackend = useCallback(
    async (payload: BackendReadyPayload) => {
      if (enteringRef.current || abortingRef.current) return;
      enteringRef.current = true;
      setEntering(true);
      let firstError: unknown;
      try {
        try {
          await authenticateBackend(payload);
        } catch (error) {
          if (abortingRef.current) return;
          // Reopening a window must not reset credentials or stop a live scheduler.
          if (resumingWindow.current) throw error;
          firstError = error;
          const recovered = await invoke<BackendReadyPayload>(
            "updater_reset_backend_auth_and_restart"
          );
          if (abortingRef.current) return;
          setBackendReady(recovered);
          await authenticateBackend(recovered, true);
        }
        if (!abortingRef.current) void useWebSocketStore.getState().init();
      } catch (retryError) {
        if (!abortingRef.current)
          showWorkflowFailure({
            step: "auth",
            message: firstError ? `${firstError}\n\n${retryError}` : String(retryError),
          });
      } finally {
        enteringRef.current = false;
        setEntering(false);
      }
    },
    [authenticateBackend, showWorkflowFailure]
  );

  const retryRuntime = async () => {
    if (enteringRef.current) return;
    enteringRef.current = true;
    setEntering(true);
    setFailure(null);
    try {
      const state = useWebSocketStore.getState();
      await state.setTransportMode(state.transportMode);
    } catch (error) {
      showWorkflowFailure({
        step: "runtime",
        message: error instanceof Error ? error.message : String(error),
      });
    } finally {
      enteringRef.current = false;
      setEntering(false);
    }
  };

  /** Handles the handle abort interaction. */
  const handleAbort = useCallback(async () => {
    if (abortingRef.current) return;
    abortingRef.current = true;
    resumingIdleUpdate.current = false;
    resumingWindow.current = false;
    pendingWorkflowRef.current = null;
    workflowStartedRef.current = false;
    setBackendReady(null);
    resetSetupConnection();
    try {
      await invoke("updater_abort_workflow", {
        request: {
          cleanup: true,
        },
      });
    } catch (error) {
      abortingRef.current = false;
      throw error;
    }
    captureRef.current = null;
    setSessionId(null);
    setTerminalTranscript("");
    setTranscriptError(null);
    setStarted(false);
    setSetupPhase(true);
    const migration = migrationAttemptRef.current;
    if (migration) {
      migrationAttemptRef.current = null;
      setMigrating(false);
      setInstallPath(migration.fallbackPath);
    }
  }, []);

  useEffect(() => {
    const handleEscape = (event: KeyboardEvent) => {
      if (
        !shouldCancelInstallerFromEscape(event, {
          running: started && !setupPhase && backendReady === null,
          blocked: settingModal || failure !== null,
          pending: abortingRef.current,
        })
      )
        return;
      const overlayOpen = Array.from(
        document.querySelectorAll<HTMLElement>(
          "[role='dialog'], [role='alertdialog'], [role='menu'], [role='listbox']"
        )
      ).some(
        (element) =>
          element.getClientRects().length > 0 &&
          !element.closest("[aria-hidden='true'], [hidden], [inert]")
      );
      if (overlayOpen) return;

      event.preventDefault();
      event.stopPropagation();
      void handleAbort().catch((error) => {
        toast.error(error instanceof Error ? error.message : String(error));
      });
    };
    // xterm handles keys itself, so listen before its terminal input consumes Escape.
    window.addEventListener("keydown", handleEscape, true);
    return () => window.removeEventListener("keydown", handleEscape, true);
  }, [started, setupPhase, backendReady, settingModal, failure, handleAbort]);

  const copyFailureLogs = async () => {
    if (await copyBrowserText(failureLogs)) toast.success(t("log.copied"));
    else toast.error(t("settings.systemLogs.copyFailed"));
  };

  const returnToSetup = async () => {
    setFailure(null);
    try {
      await handleAbort();
    } catch (error) {
      toast.error(error instanceof Error ? error.message : String(error));
    }
  };

  useEffect(() => {
    const unlisten = listen<BackendReadyPayload>("updater://backend-ready", (event) => {
      if (abortingRef.current || !workflowStartedRef.current) return;
      const ready = async () => {
        const migration = migrationAttemptRef.current;
        if (migration) {
          // Commit the migrated install path only after the backend is ready.
          await StorageUtil.setDurable("base_dir", migration.path);
          if (abortingRef.current || migrationAttemptRef.current !== migration) return;
          migrationAttemptRef.current = null;
          setMigrating(false);
        }
        setBackendReady(event.payload);
        void connectBackend(event.payload);
      };
      void ready().catch((error) => {
        if (!abortingRef.current) {
          showWorkflowFailure({
            step: "configuration",
            message: error instanceof Error ? error.message : String(error),
          });
        }
      });
    });

    return () => {
      unlisten.then((f) => f());
    };
  }, [connectBackend, showWorkflowFailure]);

  useEffect(() => {
    if (setupCompletedRef.current) return;
    setupCompletedRef.current = true;

    (async () => {
      try {
        resumingWindow.current = await invoke<boolean>("lightweight_resume");
        if (!resumingWindow.current) {
          await invoke("updater_abort_workflow", {
            request: { cleanup: false, emitEvents: false },
          }).catch(() => undefined);
        }
        const startup = await invoke<StartupState>("updater_get_startup_state");
        const root = startup.installPath || startup.defaultInstallPath;
        const configSeparator = Math.max(
          startup.configPath.lastIndexOf("/"),
          startup.configPath.lastIndexOf("\\")
        );
        const configIsAbsolute = /^(?:[A-Za-z]:[\\/]|[\\/])/.test(startup.configPath);
        setInstallDisplayPath(
          startup.portable && configIsAbsolute && configSeparator >= 0
            ? startup.configPath.slice(0, configSeparator + 1)
            : startup.defaultInstallPath
        );
        setPortable(startup.portable);
        setInstallPath(root);
        setConfig(startup.config);
        if (resumingWindow.current) {
          const port = StorageUtil.get<number>("baseBackendPort");
          if (!port || !Number.isInteger(port) || port < 1 || port > 65535)
            throw new Error(t("installer.backendNotReady"));
          markDesktopAutostartHandled();
          const endpoint = { baseBackendAddr: "127.0.0.1", baseBackendPort: port };
          setBackendReady(endpoint);
          await connectBackend(endpoint);
          return;
        }
        let migration = startup.legacyMigrationPending;
        let showManualSetup = false;
        if (startup.legacyMigrationAvailable) {
          const accept = await ask(t("installer.legacyMigrationPrompt"), {
            title: t("installer.legacyMigrationTitle"),
            okLabel: t("installer.legacyMigrationYes"),
            cancelLabel: t("installer.legacyMigrationNo"),
          });
          try {
            migration = await invoke<LegacyAppearance | null>("updater_decide_legacy_migration", {
              accept,
            });
            showManualSetup = accept && migration === null;
          } catch {
            migration = null;
            showManualSetup = true;
          }
        }
        if (showManualSetup) {
          toast.warning(t("installer.legacyMigrationFallback"));
          return;
        }

        if (migration) {
          const path = startup.portable ? root : migration.installPath;
          migrationAttemptRef.current = { path: startup.portable ? "." : path, fallbackPath: root };
          setMigrating(true);
          setInstallPath(path);
          const { language, theme } = migration;
          if (theme === "light" || theme === "dark") {
            setTheme(theme);
            setUISettings((settings) => ({ ...settings, theme }));
          }
          if (language && (await loadLocale(language))) {
            setUISettings((settings) => ({ ...settings, lang: language }));
          }
          await startInstall(path, startup.config, true);
        } else if (startup.baasRootExistsNonEmpty && root) {
          const resume = StorageUtil.get<unknown>(IDLE_UPDATE_RESUME_KEY);
          const storageRoot = startup.portable ? "." : root;
          const pendingResume = isUpdateResumeStateForRoot(resume, storageRoot) ? resume : undefined;
          resumingIdleUpdate.current = Boolean(
            pendingResume && Object.keys(pendingResume.running).length
          );
          await startInstall(root, startup.config, false, pendingResume);
        }
      } catch (error) {
        setConfig((current) => current ?? {});
        setFailure({
          step: "startup",
          message: error instanceof Error ? error.message : String(error),
        });
      } finally {
        setStartupPending(false);
      }
    })();
  }, [connectBackend, setTheme, setUISettings, startInstall, t]);

  return (
    <TauriSelfUpdateProvider backendReady={false}>
      <InstallerLayout title={t("installer.title.wizard")} filling={!setupPhase && started}>
        {setupPhase && !startupPending && !backendReady && config && (
          <InstallPreflight
            updatesDisabled={setupNoUpdate(config)}
            channelLabel={
              config.general?.channel === "dev" ? t("updateChannel.dev") : t("updateChannel.stable")
            }
            transportLabel={
              transport === "shm"
                ? t("transport.shm")
                : transport === "pipe"
                  ? t("transport.pipe")
                  : t("transport.websocket")
            }
            onAdvanced={() => setSettingModal(true)}
            onCancel={() => void exit(0)}
            onStart={() => void startInstall()}
          >
            <PathSelector
              path={installPath}
              displayPath={installDisplayPath}
              setPath={setInstallPath}
              disabled={portable || migrating}
            />
            <p className="mt-2 text-xs leading-5 text-muted-foreground">
              {portable ? t("installer.portableHint") : t("installer.directoryHint")}
            </p>
          </InstallPreflight>
        )}

        {setupPhase && (startupPending || backendReady) && (
          <div
            className="flex min-h-48 items-center justify-center gap-2 text-sm text-muted-foreground"
            role="status"
          >
            <Loader2 className="size-4 animate-spin" />
            {t("version.fetching")}
          </div>
        )}
        {!setupPhase && started && (
          <div
            className="flex min-h-0 flex-1 flex-col"
            data-installer-phase={failure ? "failed" : canEnter ? "completed" : "running"}
          >
            <TermViewer
              onBackToSetup={returnToSetup}
              backDisabled={entering}
              onReady={startWorkflowWhenTerminalReady}
              onFailure={(nextFailure) => {
                if (!abortingRef.current) showWorkflowFailure(nextFailure);
              }}
              onSessionFinished={(success) => {
                if (!success && !abortingRef.current) {
                  showWorkflowFailure(
                    {
                      step: "workflow",
                      message: t("installer.workflowFailed"),
                    },
                    true
                  );
                }
              }}
            />
            {backendReady && (
              <div
                className="mt-2 flex shrink-0 flex-wrap items-center justify-between gap-3 rounded-lg border border-border bg-card px-3 py-2"
                role="status"
              >
                <div className="flex items-center gap-2.5 text-sm font-medium">
                  {canEnter ? (
                    <CheckCircle2 className="size-5 text-blue-500" aria-hidden="true" />
                  ) : (
                    !failure && <Loader2 className="size-5 animate-spin" aria-hidden="true" />
                  )}
                  {failure
                    ? t("installer.errorTitle")
                    : canEnter
                      ? t("installer.completed")
                      : t("installer.waitingRuntime")}
                </div>
                {canEnter && (
                  <CButton onClick={onEnter} className="h-8 min-w-28 px-4 py-1">
                    {t("installer.enter")}
                  </CButton>
                )}
              </div>
            )}
          </div>
        )}
        {settingModal && (
          <ConfigEditorModal
            config={config ?? {}}
            setConfig={setConfig}
            open
            onCancel={() => setSettingModal(false)}
            onConfirm={async (cdk) => {
              // The install workflow saves the current settings to the chosen directory.
              // Only a verified replacement or an explicit removal needs to persist now.
              if (cdk !== undefined) await persistConfig(installPath, config, cdk);
              setSettingModal(false);
            }}
          />
        )}
      </InstallerLayout>
      <Modal
        isOpen={failure !== null}
        onClose={migrating || backendReady ? () => void returnToSetup() : () => setFailure(null)}
        title={t("installer.errorTitle")}
        width={72}
      >
        <div className="space-y-3 max-h-[78vh] overflow-y-auto pr-1">
          <div className="text-sm max-h-36 overflow-auto pr-1">
            <div className="font-medium text-red-500">{failure?.step}</div>
            <div className="mt-1 whitespace-pre-wrap text-foreground">{failure?.message}</div>
          </div>
          <div className="rounded-lg border border-border bg-secondary/50 p-3 text-sm text-foreground">
            {canRetryRuntime ? t("installer.runtimeHint") : t("installer.errorHint")}
          </div>
          <pre
            aria-label={t("installer.logs")}
            className="rounded-md bg-slate-950 text-slate-100 p-3 max-h-[44vh] overflow-auto text-xs leading-5 font-mono whitespace-pre-wrap break-words"
          >
            {failureLogs}
          </pre>
          <div className="modal-footer">
            {canRetryRuntime && (
              <>
                <Button disabled={entering} onClick={() => void retryRuntime()}>
                  {t("installer.retryRuntime")}
                </Button>
                <Button
                  variant="outline"
                  onClick={() =>
                    void invoke("launch_logs_open").catch((error) =>
                      toast.error(String(error))
                    )
                  }
                >
                  {t("installer.openRuntimeLogs")}
                </Button>
              </>
            )}
            <Button variant="secondary" onClick={returnToSetup}>
              <RotateCcw className="w-4 h-4 mr-2" />
              {t("installer.backToSetup")}
            </Button>
            <Button variant="outline" onClick={copyFailureLogs}>
              <Copy className="w-4 h-4 mr-2" />
              {t("settings.systemLogs.copy")}
            </Button>
          </div>
        </div>
      </Modal>
      <Toaster />
    </TauriSelfUpdateProvider>
  );
};

export default SetupPage;

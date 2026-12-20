import { useEffect, useMemo, useState } from "react";
import { Check, ChevronDown, CircleAlert, Loader2, RotateCcw } from "lucide-react";
import type { LogItem } from "@/types/app";
import AndroidStartupTerminal from "@/components/AndroidStartupTerminal";
import { androidStartupLog } from "@/android/startupLog";
import { invoke } from "@/shared/TauriInvoke";
import { useAppTranslation } from "@/shared/useAppTranslation";
import { i18nKey } from "@/shared/I18nKeys";
import { useWebSocketStore } from "@/store/WebsocketStore";
import type { TranslationKey } from "@/types/i18n";
import {
  continueAndroidStartupLocally,
  retryAndroidStartupUpdate,
  useAndroidStartupUpdateStore,
} from "@/android/StartupBackendUpdate";
import {
  resolveAndroidInstallState,
  androidInstallProgressId,
  androidInstallDisplayState,
  submitAndroidInstallChannel,
  type AndroidBootstrap,
  type AndroidInstallChannel,
  type AndroidStartupState,
} from "@/android/installState";

type StepState = "pending" | "running" | "done" | "failed";

/** Step ids the bootstrap reports, in display order. */
const STEP_IDS = [
  "storage",
  "channel",
  "download",
  "extract",
  "adapt",
  "service",
  "ocr",
  "resources",
] as const;

const STEP_LABELS: Record<string, TranslationKey> = {
  storage: "androidSetup.stepStorage",
  channel: "androidSetup.stepChannel",
  download: "androidSetup.stepDownload",
  extract: "androidSetup.stepExtract",
  adapt: "androidSetup.stepAdapt",
  service: "androidSetup.stepService",
  ocr: "androidSetup.stepOcr",
  resources: "androidSetup.stepResources",
  update: "androidSetup.stepUpdate",
};

const UPDATE_LABELS: Record<string, TranslationKey> = {
  waiting: "androidSetup.stepUpdate",
  checking: "androidSetup.updateChecking",
  "waiting-idle": "androidSetup.updateWaitingIdle",
  updating: "androidSetup.updateApplying",
  restarting: "androidSetup.updateRestarting",
  restoring: "androidSetup.updateRestoring",
  ready: "androidSetup.stateDone",
  failed: "androidSetup.stateFailed",
};

const STATE_LABELS: Record<string, TranslationKey> = {
  pending: "androidSetup.statePending",
  running: "androidSetup.stateRunning",
  done: "androidSetup.stateDone",
  failed: "androidSetup.stateFailed",
  waiting: "androidSetup.awaitingConfirmation",
};

/** Maps a legacy stage name to the step that is currently executing. */
const stageIndex = (stage?: string) => {
  switch (stage) {
    case "channel":
      return 1;
    case "runtime":
      return 2;
    case "service":
      return 5;
    case "failed":
      return -1;
    default:
      return 0;
  }
};

/** Falls back to stage-derived rows only for a status file written by an older build. */
const normalizeSteps = (
  bootstrap: AndroidBootstrap
): { id: string; state: StepState; detail: string }[] => {
  if (bootstrap.steps?.length) {
    return bootstrap.steps.map((step, index) => ({
      id: step.id ?? STEP_IDS[index] ?? `step${index}`,
      state: (step.state as StepState) ?? "pending",
      detail: step.detail ?? "",
    }));
  }
  const active = stageIndex(bootstrap.stage);
  return STEP_IDS.map((id, index) => ({
    id,
    state: bootstrap.error
      ? index === active
        ? "failed"
        : index < active
          ? "done"
          : "pending"
      : index < active
        ? "done"
        : index === active
          ? "running"
          : "pending",
    detail: index === active ? (bootstrap.installMessage ?? "") : "",
  }));
};

const GROUPS = [
  ["storage", "channel"],
  ["download", "extract", "adapt"],
  ["service", "ocr", "resources"],
  ["connect", "auth", "sync", "update"],
];

/** Android setup: a real channel choice for a first install, then backend-reported steps. */
export default function AndroidInstallStepper({ history }: { history: LogItem[] }) {
  const { t } = useAppTranslation();
  const [state, setState] = useState<AndroidStartupState>({});
  const [failure, setFailure] = useState("");
  const [pollFailure, setPollFailure] = useState("");
  const [pendingChannel, setPendingChannel] = useState<AndroidInstallChannel | null>(null);
  const [channelBusy, setChannelBusy] = useState(false);
  const [retrying, setRetrying] = useState(false);
  const [showDetails, setDetails] = useState<boolean | null>(null);
  const [tablet, setTablet] = useState(
    () => window.matchMedia("(min-width: 740px) and (min-height: 660px)").matches
  );
  useEffect(() => {
    const query = window.matchMedia("(min-width: 740px) and (min-height: 660px)");
    const resize = () => setTablet(query.matches);
    query.addEventListener("change", resize);
    return () => query.removeEventListener("change", resize);
  }, []);
  const details = showDetails ?? tablet;
  const [fullscreen, setFullscreen] = useState(false);

  const apk = useWebSocketStore((s) => s.versionStore.tauri);
  const verified = useWebSocketStore((s) => s._server_verified);
  const phase = useWebSocketStore((s) => s._auth_phase);
  const authError = useWebSocketStore((s) => s._auth_error);
  const uiReady = useWebSocketStore((s) => s._client_data_ready);
  const startupUpdate = useAndroidStartupUpdateStore();

  useEffect(() => {
    let disposed = false;
    let timer: ReturnType<typeof setTimeout>;
    const poll = async () => {
      try {
        const next = await invoke<AndroidStartupState>("updater_get_startup_state");
        if (disposed) return;
        setState(next);
        setPollFailure("");
      } catch (error) {
        if (!disposed) setPollFailure(String(error));
      } finally {
        if (!disposed) timer = setTimeout(poll, 500);
      }
    };
    void poll();
    return () => {
      disposed = true;
      clearTimeout(timer);
    };
  }, []);

  const bootstrap = state.bootstrap ?? {};
  const updateDetail = t(i18nKey(UPDATE_LABELS[startupUpdate.phase]));
  const {
    selectedChannel,
    awaitingChannel,
    showChannelChoice,
    backendError,
    clientError,
    resourcesReady,
  } = resolveAndroidInstallState(state, pendingChannel, authError);
  const backendSteps = normalizeSteps(bootstrap);
  const clientLabels: Record<string, string> = {
    connect: t("androidSetup.clientConnect"),
    auth: t("androidSetup.clientAuth"),
    sync: t("androidSetup.clientSync"),
  };
  const stepLabel = (id: string) =>
    clientLabels[id] ?? t(i18nKey(STEP_LABELS[id] ?? "androidSetup.stepService"));
  const clientSteps = [
    { id: "connect", done: verified },
    { id: "auth", done: phase === "authenticated" },
    { id: "sync", done: uiReady },
  ];
  const updateActive = startupUpdate.phase !== "waiting";
  const updateFailed = startupUpdate.phase === "failed";
  const error = backendError || failure || pollFailure || startupUpdate.error || clientError;
  const clientStep = clientSteps.find((step) => !step.done)?.id;
  const activeStepId =
    backendSteps.find((step) => step.state === "failed")?.id ??
    (awaitingChannel
      ? "channel"
      : updateFailed || (resourcesReady && updateActive)
        ? "update"
        : resourcesReady || clientError
          ? (clientStep ?? "update")
          : (androidInstallProgressId(backendSteps, bootstrap.currentStep) ?? "storage"));
  const currentGroup = GROUPS.findIndex((ids) => ids.includes(activeStepId));
  const currentLabel =
    activeStepId === "update" && !updateFailed && updateActive
      ? updateDetail
      : stepLabel(activeStepId);
  const steps = [
    ...backendSteps,
    ...clientSteps.map(({ id, done }) => ({
      id,
      state: done ? "done" : id === activeStepId ? "running" : "pending",
    })),
    {
      id: "update",
      state: updateFailed
        ? "failed"
        : startupUpdate.phase === "ready"
          ? "done"
          : updateActive
            ? "running"
            : "pending",
    },
  ];
  const startedAt = state.bootstrap?.startedAt;
  const logLines = useMemo(
    () => androidStartupLog(state.startupLog ?? "", startedAt, history),
    [state.startupLog, startedAt, history]
  );

  const selectChannel = async () => {
    if (channelBusy) return;
    setChannelBusy(true);
    setFailure("");
    try {
      await submitAndroidInstallChannel(invoke, selectedChannel, !!backendError);
    } catch (error) {
      setFailure(String(error));
    } finally {
      setChannelBusy(false);
    }
  };

  const retry = async () => {
    if (retrying) return;
    setRetrying(true);
    setFailure("");
    try {
      const backendRestarted = !!backendError || startupUpdate.phase !== "failed";
      if (backendRestarted) {
        const result = await invoke<{ restartScheduled?: boolean }>("updater_restart_backend");
        if (result?.restartScheduled !== true)
          throw new Error("Android backend restart was not scheduled");
      }
      await retryAndroidStartupUpdate({ backendRestarted });
    } catch (error) {
      setFailure(String(error));
    } finally {
      setRetrying(false);
    }
  };

  return (
    <main
      data-android-setup
      aria-label={t("androidSetup.title")}
      className="fixed inset-0 flex min-h-0 flex-col bg-background text-foreground"
    >
      <div className="android-setup-body mx-auto flex min-h-0 w-full max-w-6xl flex-1 flex-col gap-4 p-4">
        {!fullscreen && (
          <div className="android-setup-summary flex min-h-0 shrink-0 flex-col gap-4 overflow-y-auto">
            <header
              aria-label={t("androidSetup.startup")}
              className="flex min-h-8 items-center gap-2"
            >
              <img src="/images/logo.png" alt="" className="size-8 object-contain" />
              <span className="text-lg font-semibold tracking-tight">BAAS</span>
              {!showChannelChoice && bootstrap.channel && (
                <span className="rounded-md bg-muted px-2 py-1 text-xs font-medium text-muted-foreground">
                  {selectedChannel === "stable"
                    ? t("androidSetup.channelStable")
                    : t("androidSetup.channelDev")}
                </span>
              )}
              <span
                className={
                  "ml-auto flex items-center gap-1.5 text-xs font-medium " +
                  (error ? "text-red-600 dark:text-red-400" : "text-muted-foreground")
                }
              >
                {error ? (
                  <CircleAlert size={15} />
                ) : awaitingChannel ? null : startupUpdate.phase === "ready" ? (
                  <Check size={15} />
                ) : (
                  <Loader2 size={14} className="animate-spin text-primary-500" />
                )}
                {error
                  ? t("androidSetup.stateFailed")
                  : awaitingChannel
                    ? t("androidSetup.awaitingConfirmation")
                    : startupUpdate.phase === "ready"
                      ? t("androidSetup.stateDone")
                      : t("androidSetup.stateRunning")}
              </span>
            </header>
            <section className="min-w-0" aria-label={t("androidSetup.progress")}>
              <button
                type="button"
                aria-expanded={details}
                aria-controls="setup-steps"
                onClick={() => setDetails(!details)}
                className="flex min-h-11 w-full items-center gap-2 text-left"
              >
                <span className="min-w-0 flex-1 text-xl font-semibold tracking-tight" role="status">
                  {currentLabel}
                </span>
                <span className="text-xs tabular-nums text-muted-foreground">
                  {Math.max(0, currentGroup) + 1} / {GROUPS.length}
                </span>
                <ChevronDown
                  size={16}
                  className={
                    "text-muted-foreground transition-transform " + (details ? "rotate-180" : "")
                  }
                />
              </button>
              <div aria-hidden className="mt-2 flex gap-1.5">
                {GROUPS.map((group, index) => (
                  <div
                    key={group[0]}
                    className={
                      "h-1.5 flex-1 rounded-full " +
                      (index === currentGroup && error
                        ? "bg-red-500"
                        : index < currentGroup || startupUpdate.phase === "ready"
                          ? "bg-primary-500"
                          : index === currentGroup
                            ? "bg-primary-500/55"
                            : "bg-muted")
                    }
                  />
                ))}
              </div>
            </section>
            {apk && !apk.disabled && (
              <div className="flex min-w-0 items-start gap-2 text-xs leading-5 text-muted-foreground">
                <span className="shrink-0 font-medium text-foreground">APK</span>
                <span className="min-w-0 flex-1 [overflow-wrap:anywhere]">
                  {apk.checking
                    ? t("update.tauriChecking")
                    : apk.error
                      ? t("version.checkError")
                      : apk.missingPackage
                        ? t("update.androidPackageUnavailable")
                        : apk.updateAvailable
                          ? t("update.tauriAvailable")
                          : t("update.tauriUpToDate")}
                </span>
                {!apk.checking && !apk.error && (
                  <span className="shrink-0 tabular-nums">
                    {apk.updateAvailable ? apk.version : apk.currentVersion}
                  </span>
                )}
              </div>
            )}
            {showChannelChoice && (
              <section className="grid gap-3" aria-label={t("androidSetup.channelTitle")}>
                <div
                  className="grid grid-cols-2 gap-2"
                  role="radiogroup"
                  aria-label={t("androidSetup.channelTitle")}
                >
                  {(["stable", "dev"] as const).map((value) => {
                    const selected = value === selectedChannel;
                    return (
                      <button
                        key={value}
                        type="button"
                        role="radio"
                        aria-checked={selected}
                        disabled={channelBusy}
                        onClick={() => setPendingChannel(value)}
                        className={
                          "flex min-h-12 items-center justify-between gap-2 rounded-xl border px-3 text-sm font-medium " +
                          (selected
                            ? "border-primary-500 bg-primary-500/5"
                            : "border-border bg-card text-muted-foreground")
                        }
                      >
                        {value === "stable"
                          ? t("androidSetup.channelStable")
                          : t("androidSetup.channelDev")}
                        {selected && <Check className="text-primary-500" size={18} />}
                      </button>
                    );
                  })}
                </div>
                <button
                  type="button"
                  onClick={() => void selectChannel()}
                  disabled={channelBusy}
                  className="flex min-h-11 items-center justify-center gap-2 rounded-xl bg-primary-500 px-3 text-sm font-medium text-white disabled:opacity-60"
                >
                  {channelBusy && <Loader2 size={16} className="animate-spin" />}
                  {channelBusy ? t("androidSetup.waiting") : t("androidSetup.confirmInstall")}
                </button>
              </section>
            )}
            {error && (
              <section
                role="alert"
                aria-label={t("androidSetup.errorTitle")}
                className="space-y-2 rounded-xl bg-red-500/5 p-3"
              >
                <p className="max-h-24 overflow-y-auto text-xs leading-5 whitespace-pre-wrap text-red-700 [overflow-wrap:anywhere] dark:text-red-300">
                  {error}
                </p>
                {!showChannelChoice && (
                  <button
                    type="button"
                    disabled={retrying}
                    onClick={() => void retry()}
                    className="flex min-h-11 w-full items-center justify-center gap-2 rounded-lg bg-foreground px-3 text-sm font-medium text-background disabled:opacity-60"
                  >
                    <RotateCcw size={15} />
                    {retrying ? t("androidSetup.waiting") : t("androidSetup.retry")}
                  </button>
                )}
              </section>
            )}
            {startupUpdate.canContinueLocal && !backendError && resourcesReady && (
              <button
                type="button"
                onClick={continueAndroidStartupLocally}
                className="min-h-11 rounded-xl border border-border px-3 text-sm font-medium"
              >
                {t("androidSetup.continueLocal")}
              </button>
            )}
            <ol
              id="setup-steps"
              hidden={!details}
              className="shrink-0 rounded-xl bg-muted/60 px-3 py-1"
            >
              {steps.map((step) => {
                const active = activeStepId === step.id;
                const state =
                  active && error ? "failed" : androidInstallDisplayState(step, awaitingChannel);
                return (
                  <li
                    key={step.id}
                    data-step-state={state}
                    aria-current={active ? "step" : undefined}
                    className={
                      "flex min-h-8 items-center gap-2 text-xs " +
                      (state === "failed"
                        ? "text-red-600 dark:text-red-400"
                        : active
                          ? "font-semibold text-primary-600 dark:text-primary-400"
                          : "text-muted-foreground")
                    }
                  >
                    <span className="grid size-4 shrink-0 place-items-center">
                      {state === "done" ? (
                        <Check size={14} className="text-primary-500" />
                      ) : state === "failed" ? (
                        <CircleAlert size={14} />
                      ) : (
                        <span
                          className={
                            "size-1.5 rounded-full bg-current " + (active ? "" : "opacity-40")
                          }
                        />
                      )}
                    </span>
                    <span className="min-w-0 flex-1">{stepLabel(step.id)}</span>
                    <span>{t(i18nKey(STATE_LABELS[state] ?? "androidSetup.statePending"))}</span>
                  </li>
                );
              })}
            </ol>
          </div>
        )}
        <AndroidStartupTerminal
          key={startedAt}
          lines={logLines}
          fullscreen={fullscreen}
          onToggle={() => setFullscreen(!fullscreen)}
        />
      </div>
    </main>
  );
}

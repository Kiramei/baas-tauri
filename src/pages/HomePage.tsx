import { IconTooltip } from "@/components/ui/Tooltip";
import React, {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { useAppTranslation } from "@/shared/useAppTranslation";
import { useApp } from "@/context/AppContext";
import CButton from "@/components/ui/CButton.tsx";
import Logger from "@/components/ui/Logger";
import AssetsDisplay from "@/components/AssetsDisplay";
import PluginHomeShortcuts from "@/components/plugins/PluginHomeShortcuts";
import { LegacyBanner } from "@/components/plugins/LegacyBanner";
import { useLegacyAppearance } from "@/shared/useLegacyAppearance";
import {
  ArrowDownToLine,
  Copy,
  FileDown,
  Keyboard,
  Logs,
  Play,
  SlidersHorizontal,
  Square,
  Webcam,
} from "lucide-react";
import { toast } from "sonner";
import { LogItem, ProfileProps } from "@/types/app";
import { TaskStatus } from "@/components/HomeTaskStatus.tsx";
import { useWebSocketStore } from "@/store/WebsocketStore";
import { formatIsoToReadable, getTimestampMs } from "@/shared/GlobalUtilities.ts";
import { useSetUISettings, useUISetting } from "@/context/UISettingsProvider.tsx";
import { RemoteDisplay } from "@/components/RemoteDisplay.tsx";
import StorageUtil from "@/shared/StorageManager.ts";
import { copyBrowserText } from "@/shared/BrowserClipboard";
import {
  androidManualControl,
  resumeAndroidAutomationBeforeStart,
  verifyAndroidManualControlOwnership,
} from "@/shared/AndroidManualControl";
import { HotkeySettingsModal } from "@/components/HotkeyConfig.tsx";
import { useTauriShortcuts } from "@/context/TauriShortcutProvider.tsx";
import {
  mergeProfileLogs,
  profileNotices,
  useProfileNotice,
  useProfileNoticeStore,
} from "@/shared/ProfileNotice";
import { buildServerOptions, isPcServer, supportsPcServers } from "@/shared/serverOptions";
import { useAndroidStartGuard } from "@/android/components/AndroidStartGuard";
import { Modal } from "@/components/ui/Modal";
import { homeSectionPresentation } from "@/shared/PluginHomeLayout";
import { usePluginHomeLayout } from "@/shared/usePluginHomeLayout";
import { requestPluginOpen } from "@/shared/Plugins";
import {
  androidPackageForServer,
  androidProfileGameSession,
  isAndroidProfileDisplayReady,
  otherRunningAndroidProfiles,
  resolveAndroidProfileGame,
  type AndroidInstalledGame,
} from "@/shared/AndroidProfileGame";

const EMPTY_LOGS: LogItem[] = [];
/** High-frequency log batches must not rerender the game panel and whole home. */
const ProfileLogView: React.FC<{ configId?: string; scrollToEnd: boolean; visible: boolean }> = ({
  configId,
  scrollToEnd,
  visible,
}) => {
  const logs = useWebSocketStore((state) =>
    visible && configId ? (state.logStore[`config:${configId}`] ?? EMPTY_LOGS) : EMPTY_LOGS
  );
  const notices = useProfileNoticeStore((state) =>
    visible ? profileNotices(state.logs, configId) : EMPTY_LOGS
  );
  const combined = useMemo(() => mergeProfileLogs(logs, notices), [logs, notices]);
  return <Logger logs={combined} scrollToEnd={scrollToEnd} />;
};
const AndroidGamePanel = React.lazy(() => import("@/android/components/AndroidGamePanel"));
const TOOL_BUTTON_CLASS =
  "flex h-8 w-8 shrink-0 items-center justify-center rounded-lg text-muted-foreground transition-colors hover:bg-secondary hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-wait disabled:opacity-40";

/**
 * Landing experience for a profile that provides orchestration controls, status, and live logs.
 */
const HomePage: React.FC<ProfileProps> = ({ profileId }) => {
  const { t } = useAppTranslation();
  const scrollToEnd = useUISetting((settings) => settings.scrollToEnd);
  const assetsDisplay = useUISetting((settings) => settings.assetsDisplay);
  const appearance = useLegacyAppearance();
  const setUiSettings = useSetUISettings();
  const { hotkeys, saveHotkeys, setShortcutsSuspended } = useTauriShortcuts();
  const { profiles, activeProfile } = useApp();
  const pid = profileId ?? activeProfile?.id;
  const profile = useMemo(
    () => profiles.find((p) => p.id === pid) ?? activeProfile ?? null,
    [profiles, pid, activeProfile]
  );
  const activeConfigId = profile?.id ?? pid;
  const notice = useProfileNotice(activeConfigId);
  const pluginHome = usePluginHomeLayout(activeConfigId, activeProfile?.id === activeConfigId);
  const homePresentation = homeSectionPresentation(
    pluginHome.layout,
    assetsDisplay,
    __WITH_ANDROID__
  );

  const scriptRunning = useWebSocketStore((state) =>
    activeConfigId ? state.statusStore[activeConfigId]?.running || false : false
  );
  const settings = useWebSocketStore((state) =>
    activeConfigId ? state.configStore[activeConfigId] : undefined
  );
  const pcProfile = isPcServer(settings?.server);
  const remoteAvailable = !__WITH_ANDROID__ && !pcProfile;
  const hotkeyAvailable = __WITH_TAURI__ && !__WITH_ANDROID__;
  const isAndroid = __WITH_ANDROID__;
  const [remoteVisible, setRemoteVisible] = useState<boolean>(false);
  const [hotkeyOpen, setHotkeyOpen] = useState(false);
  const [androidVirtualDisplayBusy, setAndroidVirtualDisplayBusy] = useState(false);
  const [androidVirtualDisplayActive, setAndroidVirtualDisplayActive] = useState(false);
  const [androidGameIssue, setAndroidGameIssue] = useState<{
    unsupported: boolean;
    server: string;
    packageName?: string;
  } | null>(null);
  const [androidBlockingProfiles, setAndroidBlockingProfiles] = useState<string[]>([]);
  const androidDisplayBinding = useSyncExternalStore(
    androidProfileGameSession.subscribe,
    androidProfileGameSession.getSnapshot,
    androidProfileGameSession.getSnapshot
  );
  const androidDisplayOperation = useRef(false);
  const androidStartGuard = useAndroidStartGuard(
    isAndroid && __WITH_TAURI__ && activeProfile?.id === activeConfigId,
    activeConfigId
  );
  const androidBusy = androidVirtualDisplayBusy || androidStartGuard.busy;

  const androidGamePackage = androidPackageForServer(settings?.server);
  const androidDisplayMatchesProfile = Boolean(
    androidVirtualDisplayActive &&
    androidDisplayBinding?.profileId === activeConfigId &&
    androidDisplayBinding?.packageName === androidGamePackage
  );
  const serverLabel = buildServerOptions(t, { selected: settings?.server }).find(
    (server) => server.value === settings?.server
  )?.label;
  const showServerLabel = Boolean(serverLabel && serverLabel !== profile?.name);

  const adbSerial = useMemo(() => {
    if (__WITH_ANDROID__) {
      return window.localStorage.getItem("baasAndroidAdbSerial")?.trim() || "auto";
    }
    const adbIP = String(settings?.adbIP ?? "").trim();
    const adbPort = String(settings?.adbPort ?? "").trim();
    if (adbIP && adbPort) return `${adbIP}:${adbPort}`;
    return adbPort || adbIP || "emulator-5556";
  }, [settings?.adbIP, settings?.adbPort]);

  const refreshAndroidVirtualDisplayStatus = useCallback(async () => {
    if (!__WITH_ANDROID__ || !__WITH_TAURI__) return false;
    try {
      const { invoke } = await import("@/shared/TauriInvoke");
      const status = await invoke<{ active: boolean; displayId?: number | null }>(
        "android_scrcpy_virtual_display_status",
        { serial: adbSerial }
      );
      const profilePackage = androidPackageForServer(
        useWebSocketStore.getState().configStore[activeConfigId ?? ""]?.server
      );
      const ready = isAndroidProfileDisplayReady(
        androidProfileGameSession.getSnapshot(),
        activeConfigId,
        profilePackage,
        status
      );
      setAndroidVirtualDisplayActive(ready);
      return ready;
    } catch (error) {
      console.warn("Android background display status failed", error);
      return false;
    }
  }, [adbSerial, activeConfigId]);

  const requireAndroidProfileGame = async (): Promise<AndroidInstalledGame | null> => {
    const server = useWebSocketStore.getState().configStore[activeConfigId ?? ""]?.server;
    try {
      const { invoke } = await import("@/shared/TauriInvoke");
      const report = await invoke<{ games: AndroidInstalledGame[] }>("android_list_games");
      const result = resolveAndroidProfileGame(server, report.games);
      if (result.state !== "ready") {
        const label = buildServerOptions(t, { selected: server }).find(
          (item) => item.value === server
        )?.label;
        setAndroidGameIssue({
          unsupported: result.state === "unsupported",
          server: label ?? String(server ?? ""),
          packageName: result.state === "missing" ? result.packageName : undefined,
        });
        return null;
      }
      return result.game;
    } catch (error) {
      notice.error(t("android.game.inspectFailed"), { description: String(error) });
      return null;
    }
  };

  const requireAndroidRunSlot = (): boolean => {
    const running = otherRunningAndroidProfiles(
      useWebSocketStore.getState().statusStore,
      activeConfigId
    );
    setAndroidBlockingProfiles(running);
    return running.length === 0;
  };

  const changeAndroidVirtualDisplay = async (
    value: boolean,
    packageName?: string
  ): Promise<boolean> => {
    if (!__WITH_ANDROID__ || !__WITH_TAURI__ || androidDisplayOperation.current) return false;
    // Recheck after permission/game checks, before native prepare can force-stop
    // the shared game or cleanup can remove another scheduler's display.
    if (!requireAndroidRunSlot()) return false;
    androidDisplayOperation.current = true;
    setAndroidVirtualDisplayBusy(true);
    try {
      const { invoke } = await import("@/shared/TauriInvoke");
      if (value) {
        let report: { displayId: number; serial: string; packageName: string } | undefined;
        for (let attempt = 0; attempt < 4; attempt += 1) {
          try {
            report = await invoke("android_prepare_scrcpy_virtual_display", {
              request: {
                serial: adbSerial,
                configId: activeConfigId,
                packageName,
                width: 1280,
                height: 720,
                density: 240,
              },
            });
            break;
          } catch (error) {
            const message = String(error);
            const connecting =
              message.includes("still connecting") || message.includes("Timed out connecting");
            if (!connecting || attempt === 3) throw error;
            await new Promise((resolve) => window.setTimeout(resolve, 1_200));
          }
        }
        if (!report) throw new Error(t("android.start.displayNotReady"));
        if (!activeConfigId || report.packageName !== packageName) {
          throw new Error(t("android.start.displayNotReady"));
        }
        androidProfileGameSession.claim({
          profileId: activeConfigId,
          packageName: report.packageName,
          displayId: report.displayId,
        });
        setAndroidVirtualDisplayActive(true);
        notice.success(t("android.start.displayOpened"));
      } else {
        if (scriptRunning && activeConfigId) {
          useWebSocketStore.getState().trigger({
            timestamp: getTimestampMs(),
            command: "stop_scheduler",
            config_id: activeConfigId,
            payload: {},
          });
        }
        await invoke("android_cleanup_scrcpy_virtual_display", { serial: adbSerial });
        androidProfileGameSession.clear();
        setAndroidVirtualDisplayActive(false);
        notice.success(t("android.start.displayClosed"));
      }
      void refreshAndroidVirtualDisplayStatus();
      return true;
    } catch (error) {
      notice.error(value ? t("android.start.displayFailed") : t("android.start.cleanupFailed"), {
        description: String(error),
      });
      void refreshAndroidVirtualDisplayStatus();
      return false;
    } finally {
      androidDisplayOperation.current = false;
      setAndroidVirtualDisplayBusy(false);
    }
  };

  const toggleAndroidVirtualDisplay = (value: boolean, packageName?: string): Promise<boolean> => {
    if (!requireAndroidRunSlot()) return Promise.resolve(false);
    return value
      ? androidStartGuard.run(async () => {
          const game = await requireAndroidProfileGame();
          if (!game) return false;
          return changeAndroidVirtualDisplay(true, game.packageName);
        })
      : androidStartGuard.run(() => changeAndroidVirtualDisplay(false, packageName), "stop");
  };

  useEffect(() => {
    if (activeProfile?.id === activeConfigId) void refreshAndroidVirtualDisplayStatus();
  }, [
    activeProfile?.id,
    activeConfigId,
    androidDisplayBinding,
    refreshAndroidVirtualDisplayStatus,
  ]);

  /**
   * Issues the scheduler start command for the active profile.
   * Guarded against duplicate submissions when a run is already active.
   */
  const startScript = async () => {
    if (!profile || !activeConfigId || scriptRunning || androidBusy) return;
    const dispatchStart = () => {
      if (__WITH_ANDROID__ && androidManualControl.isActive()) return;
      useWebSocketStore.getState().trigger(
        {
          timestamp: getTimestampMs(),
          command: "start_scheduler",
          config_id: activeConfigId,
          payload: {},
        },
        (response) => {
          console.debug("start_scheduler acknowledged", response);
          if ((response as any)?.status === "error") {
            notice.error(t("android.start.scriptFailed"), {
              description: String((response as any)?.message ?? (response as any)?.error ?? ""),
            });
          }
        }
      );
    };
    if (__WITH_ANDROID__ && __WITH_TAURI__) {
      if (!requireAndroidRunSlot()) return;
      await androidStartGuard.run(async () => {
        const game = await requireAndroidProfileGame();
        if (!game) return false;
        // An old preview can remain marked active after Shizuku has stopped.
        // Check its native state only after the fresh permission check passed.
        if (!(await refreshAndroidVirtualDisplayStatus())) {
          const prepared = await changeAndroidVirtualDisplay(true, game.packageName);
          if (!prepared || !(await refreshAndroidVirtualDisplayStatus())) return false;
        }
        if (!requireAndroidRunSlot()) return false;
        const session = androidProfileGameSession.getSnapshot();
        if (session?.profileId !== activeConfigId || session.packageName !== game.packageName)
          return false;
        const { invoke } = await import("@/shared/TauriInvoke");
        const resumed = await resumeAndroidAutomationBeforeStart(session.displayId, (request) =>
          invoke<{ resumed: boolean }>("android_game_resume_automation", { request })
        );
        if (
          !resumed ||
          androidProfileGameSession.getSnapshot() !== session ||
          !requireAndroidRunSlot()
        )
          return false;
        dispatchStart();
        return true;
      });
      return;
    }
    dispatchStart();
  };

  /**
   * Sends a stop signal to the scheduler for the active profile.
   */
  const stopScript = () => {
    if (!profile || !activeConfigId || !scriptRunning) return;
    useWebSocketStore.getState().trigger(
      {
        timestamp: getTimestampMs(),
        command: "stop_scheduler",
        config_id: activeConfigId,
        payload: {},
      },
      (response) => {
        console.debug("stop_scheduler acknowledged", response);
      }
    );
  };

  useEffect(() => {
    if (!__WITH_ANDROID__) return;
    const toggleRun = () => {
      if (androidManualControl.isActive()) return;
      // Home stays mounted per profile so the bottom action also works from
      // Settings and Configuration. Cached profiles must never receive it.
      if (activeProfile?.id !== activeConfigId) return;
      if (scriptRunning) stopScript();
      else void startScript();
    };
    window.addEventListener("baas:toggle-primary-run", toggleRun);
    return () => window.removeEventListener("baas:toggle-primary-run", toggleRun);
  });

  const getLogText = () => {
    const serverLogs = activeConfigId
      ? (useWebSocketStore.getState().logStore[`config:${activeConfigId}`] ?? EMPTY_LOGS)
      : EMPTY_LOGS;
    const activeLogs = mergeProfileLogs(
      serverLogs,
      profileNotices(useProfileNoticeStore.getState().logs, activeConfigId)
    );
    return activeLogs
      .map((entry) => `[${formatIsoToReadable(entry.time)}] ${entry.level}: ${entry.message}`)
      .join("\n");
  };

  const copyLog = async () => {
    const copied = await copyBrowserText(getLogText());
    if (copied) toast.success(t("log.copied"));
    else toast.error(t("settings.systemLogs.copyFailed"));
  };

  const pad = (n: number) => n.toString().padStart(2, "0");
  const exportLog = async () => {
    const now = new Date();
    const formattedDate = `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}_${pad(now.getHours())}-${pad(now.getMinutes())}-${pad(now.getSeconds())}`;
    await StorageUtil.download(
      `logs-${activeConfigId ?? "profile"}-${formattedDate}.txt`,
      getLogText(),
      t
    );
  };

  return (
    <div
      className={`flex h-full min-h-0 min-w-0 flex-col text-foreground ${isAndroid ? "gap-2" : "gap-5"}`}
    >
      {pcProfile && !supportsPcServers() && (
        <p role="status" className="text-sm leading-5 text-muted-foreground">
          {t("server.pcWindowsOnly")}
        </p>
      )}
      {!isAndroid && (
        <div className="flex min-w-0 shrink-0 flex-wrap items-center justify-between gap-x-4 gap-y-3">
          <div className="min-w-0">
            <div className="flex min-w-0 items-center gap-2.5">
              <h1 className="min-w-0 truncate text-[16px] font-medium leading-6 tracking-[-0.01em]">
                {profile?.name ?? t("nav.home")}
              </h1>
              {showServerLabel && (
                <span className="shrink-0 rounded-md bg-secondary/70 px-1.5 py-0.5 text-[10px] leading-4 text-muted-foreground">
                  {serverLabel}
                </span>
              )}
            </div>
          </div>

          <div className="ml-auto flex shrink-0 items-center gap-1">
            {homePresentation.edit && (
              <IconTooltip content={t("plugins.homeEditor.edit")}>
                <button
                  type="button"
                  aria-label={t("plugins.homeEditor.edit")}
                  onClick={() => requestPluginOpen("baas.home-editor")}
                  className={TOOL_BUTTON_CLASS}
                >
                  <SlidersHorizontal className="size-4" strokeWidth={1.6} />
                </button>
              </IconTooltip>
            )}
            {remoteAvailable && (
              <IconTooltip content={t("remote.emulator")}>
                <button
                  type="button"
                  onClick={() => setRemoteVisible((visible) => !visible)}
                  aria-label={t("remote.emulator")}
                  aria-pressed={remoteVisible}
                  className={`${TOOL_BUTTON_CLASS} ${remoteVisible ? "bg-secondary text-foreground" : ""}`}
                >
                  <Webcam className="h-4 w-4" strokeWidth={1.6} />
                </button>
              </IconTooltip>
            )}
            {hotkeyAvailable && (
              <IconTooltip content={t("hotkey")}>
                <button
                  type="button"
                  onClick={() => setHotkeyOpen(true)}
                  aria-label={t("hotkey")}
                  className={TOOL_BUTTON_CLASS}
                >
                  <Keyboard className="h-4 w-4" strokeWidth={1.6} />
                </button>
              </IconTooltip>
            )}
            <CButton
              onClick={scriptRunning ? stopScript : startScript}
              aria-label={scriptRunning ? t("common.stop") : t("common.start")}
              variant={scriptRunning ? "danger" : "primary"}
              className="ml-2 h-8.5 gap-1.5 rounded-lg px-3.5 py-0 text-xs"
              disabled={androidBusy}
            >
              {scriptRunning ? (
                <Square className="h-3 w-3" fill="currentColor" strokeWidth={1.6} />
              ) : (
                <Play className="h-3.5 w-3.5" fill="currentColor" strokeWidth={1.6} />
              )}
              {androidBusy
                ? t("home.preparing")
                : scriptRunning
                  ? t("common.stop")
                  : t("common.start")}
            </CButton>
          </div>
        </div>
      )}

      {isAndroid && homePresentation.edit && (
        <button
          type="button"
          onClick={() => requestPluginOpen("baas.home-editor")}
          className="ml-auto flex min-h-11 shrink-0 items-center gap-2 rounded-lg px-3 text-xs text-muted-foreground hover:bg-secondary hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring"
        >
          <SlidersHorizontal className="size-4" aria-hidden="true" />
          {t("plugins.homeEditor.edit")}
        </button>
      )}

      {hotkeyAvailable && (
        <HotkeySettingsModal
          isOpen={hotkeyOpen}
          value={hotkeys}
          onRecordingChange={setShortcutsSuspended}
          onClose={async (toSave, draft) => {
            setShortcutsSuspended(false);
            if (!toSave) {
              setHotkeyOpen(false);
              return;
            }

            const report = await saveHotkeys(draft ?? hotkeys);
            if (report.rejected.length > 0) {
              notice.error(t("hotkey.fixInvalid"), {
                description: report.rejected
                  .map((item) => `${item.accelerator}: ${item.reason}`)
                  .join("; "),
              });
              return;
            }
            setHotkeyOpen(false);
            notice.success(t("settings.updateSuccess"));
          }}
        />
      )}

      {isAndroid && __WITH_TAURI__ && (
        <React.Suspense
          fallback={<div className="h-14 shrink-0 animate-pulse rounded-xl bg-secondary" />}
        >
          <AndroidGamePanel
            profileId={activeConfigId}
            active={activeProfile?.id === activeConfigId}
            configuredPackage={androidGamePackage}
            virtualDisplayActive={androidDisplayMatchesProfile}
            virtualDisplayBusy={androidBusy}
            onBeforeManualControl={async () => {
              if (!activeConfigId || !requireAndroidRunSlot())
                throw new Error("The Android game session is unavailable");
              await verifyAndroidManualControlOwnership(useWebSocketStore.getState, activeConfigId);
            }}
            onToggleVirtualDisplay={toggleAndroidVirtualDisplay}
          />
        </React.Suspense>
      )}

      {androidStartGuard.dialog}

      <Modal
        isOpen={isAndroid && activeProfile?.id === activeConfigId && androidGameIssue !== null}
        onClose={() => setAndroidGameIssue(null)}
        title={
          androidGameIssue?.unsupported
            ? t("android.start.unsupportedGameTitle")
            : t("android.start.missingGameTitle")
        }
      >
        <p className="text-sm leading-6 text-muted-foreground">
          {androidGameIssue?.unsupported
            ? t("android.start.unsupportedGameDescription", {
                profile: profile?.name,
                server: androidGameIssue.server,
              })
            : t("android.start.missingGameDescription", {
                profile: profile?.name,
                server: androidGameIssue?.server,
              })}
        </p>
        {androidGameIssue?.packageName && (
          <p className="mt-3 break-all font-mono text-xs text-muted-foreground">
            {androidGameIssue.packageName}
          </p>
        )}
        <div className="modal-footer">
          <CButton onClick={() => setAndroidGameIssue(null)}>{t("common.close")}</CButton>
        </div>
      </Modal>

      <Modal
        isOpen={
          isAndroid && activeProfile?.id === activeConfigId && androidBlockingProfiles.length > 0
        }
        onClose={() => setAndroidBlockingProfiles([])}
        title={t("android.start.otherProfileRunningTitle")}
      >
        <p className="text-sm leading-6 text-muted-foreground">
          {t("android.start.otherProfileRunningDescription", {
            profiles: androidBlockingProfiles
              .map((id) => profiles.find((item) => item.id === id)?.name ?? id)
              .join(", "),
            profile: profile?.name,
          })}
        </p>
        <div className="modal-footer">
          <CButton onClick={() => setAndroidBlockingProfiles([])}>{t("common.close")}</CButton>
        </div>
      </Modal>

      <div
        className={`flex min-h-0 min-w-0 flex-1 flex-col ${isAndroid ? "gap-2" : "gap-5"}`}
        data-home-sections
      >
        {appearance?.banner && (
          <LegacyBanner
            appearance={appearance}
            order={
              appearance.bannerPosition === "top" ? -1 : homePresentation.order.indexOf("logs")
            }
          />
        )}
        <div
          className="min-w-0 shrink-0 empty:hidden"
          hidden={!homePresentation.visible.shortcuts}
          style={{ order: homePresentation.order.indexOf("shortcuts") }}
          data-home-section="shortcuts"
        >
          <PluginHomeShortcuts cards={pluginHome.cards} />
        </div>
        {activeConfigId && (
          <>
            <div
              className="min-w-0 shrink-0"
              hidden={!homePresentation.visible.assets}
              style={{ order: homePresentation.order.indexOf("assets") }}
              data-home-section="assets"
            >
              {homePresentation.visible.assets && <AssetsDisplay profileId={activeConfigId} />}
            </div>
            <div
              className="min-w-0 shrink-0"
              hidden={!homePresentation.visible.tasks}
              style={{ order: homePresentation.order.indexOf("tasks") }}
              data-home-section="tasks"
            >
              {homePresentation.visible.tasks && <TaskStatus profileId={activeConfigId} />}
            </div>
          </>
        )}

        {/* Logs form the main workspace; controls stay quiet until they are needed. */}
        <section
          className={`home-log-workspace home-log-surface flex min-w-0 flex-1 flex-col overflow-hidden rounded-[14px] bg-(--log-surface) shadow-(--log-card-shadow) ${isAndroid ? "min-h-40" : "min-h-64"}`}
          style={{ order: homePresentation.order.indexOf("logs") }}
          data-home-section="logs"
        >
          <div className="home-log-toolbar flex shrink-0 items-center justify-between gap-3 px-3 py-2.5 border-b border-b-(--workspace-divider)">
            <h2 className="flex min-w-0 items-center gap-2 text-[13px] font-medium leading-5">
              <Logs className="h-3.5 w-3.5 text-muted-foreground" strokeWidth={1.6} />
              {t("log")}
            </h2>
            <div className="flex shrink-0 items-center gap-1">
              <IconTooltip content={t("log.scroll.detail")}>
                <button
                  type="button"
                  onClick={() =>
                    setUiSettings((state) => ({ ...state, scrollToEnd: !scrollToEnd }))
                  }
                  aria-label={t("log.scroll")}
                  aria-pressed={scrollToEnd}
                  className={`flex h-7 w-7 items-center justify-center rounded-md transition-colors hover:bg-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring ${scrollToEnd ? "bg-secondary/70 text-foreground" : "text-muted-foreground"}`}
                >
                  <ArrowDownToLine className="h-3.5 w-3.5" strokeWidth={1.6} />
                </button>
              </IconTooltip>
              <IconTooltip content={t("log.export")}>
                <button
                  type="button"
                  onClick={exportLog}
                  aria-label={t("log.export")}
                  className="flex h-7 w-7 items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-secondary hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                >
                  <FileDown className="h-3.5 w-3.5" strokeWidth={1.6} />
                </button>
              </IconTooltip>
              <IconTooltip content={t("log.copy")}>
                <button
                  type="button"
                  onClick={copyLog}
                  aria-label={t("log.copy")}
                  className="flex h-7 w-7 items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-secondary hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                >
                  <Copy className="h-3.5 w-3.5" strokeWidth={1.6} />
                </button>
              </IconTooltip>
            </div>
          </div>
          <div className="home-log-body relative flex min-h-0 min-w-0 flex-1 overflow-hidden py-2 px-2">
            {remoteAvailable && remoteVisible && activeConfigId && (
              <RemoteDisplay profileId={activeConfigId} />
            )}
            <ProfileLogView
              configId={activeConfigId}
              scrollToEnd={scrollToEnd}
              visible={activeProfile?.id === activeConfigId}
            />
          </div>
        </section>
      </div>
    </div>
  );
};

export default HomePage;

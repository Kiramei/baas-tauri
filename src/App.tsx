import React, { Suspense, useCallback, useEffect, useLayoutEffect, useState } from "react";
import { AppProvider, useApp } from "@/context/AppContext";
import { ThemeProvider } from "@/context/ThemeProvider";
import GlobalContextMenu from "@/components/GlobalContextMenu";
import type { Variants } from "framer-motion";
import { motion, MotionConfig } from "framer-motion";
import { Toaster } from "@/components/ui/Sonner";
import { PageKey } from "@/types/app";
import i18n from "@/shared/I18nTranslator.ts";
import { toast } from "sonner";
import BAComet from "@/components/ui/BAComet.tsx";
import { UISettingsProvider, useUISetting } from "@/context/UISettingsProvider.tsx";
import ReconnectingOverlay from "@/components/ReconnectingOverlay.tsx";
import { TauriShortcutProvider } from "@/context/TauriShortcutProvider.tsx";
import { TauriSelfUpdateProvider } from "@/context/TauriSelfUpdateProvider";
import ConfigArchiveDropOverlay from "@/components/ConfigArchiveDropOverlay";
import GlobalAppearanceEffects from "@/components/GlobalAppearanceEffects";
import { DesktopTrayProvider } from "@/components/DesktopTray";
import TauriScriptNotifier from "@/components/TauriScriptNotifier";
import TauriServiceNotifier from "@/components/TauriServiceNotifier";
import LoadingPage from "@/pages/LoadingPage";
import MainLayout from "@/components/layout/MainLayout";
import HomePage from "@/pages/HomePage";
import SchedulerPage from "@/pages/SchedulerPage";
import ConfigurationPage from "@/pages/ConfigurationPage";
import SettingsPage from "@/pages/SettingsPage";
const PluginsPage = React.lazy(() => import("@/pages/PluginsPage"));
import { normalizePageKey } from "@/shared/PageKey";
import { PLUGIN_OPEN_EVENT } from "@/shared/Plugins";
import { AboutBaasProvider } from "@/context/AboutBaasProvider";
import { ProfileActionsProvider } from "@/context/ProfileActionsProvider";
import PageActivity from "@/components/PageActivity";
import SetupPage from "@/pages/SetupPage";
import StartupShellHandoff from "@/components/StartupShellHandoff";
import WindowTitlebar from "@/components/layout/WindowTitlebar";
import { WindowLayoutProvider } from "@/context/WindowLayoutProvider";
import {
  NavigationHistoryProvider,
  useNavigationHistoryController,
} from "@/context/NavigationHistoryProvider";

/**
 * Shared motion variants that keep inactive pages mounted while keeping the transition lightweight.
 */
const variants: Variants = {
  show: {
    opacity: 1,
    x: 0,
    display: "block" as const,
    transition: { type: "tween" as const, duration: 0.2, ease: "easeOut" as const },
  },
  hide: {
    opacity: 0,
    x: -24,
    transition: { type: "tween" as const, duration: 0.2, ease: "easeOut" as const },
    transitionEnd: { display: "none" },
  },
};

const lowPerformanceVariants: Variants = {
  show: {
    opacity: 1,
    x: 0,
    display: "block" as const,
    transition: { duration: 0 },
  },
  hide: {
    opacity: 0,
    x: 0,
    transition: { duration: 0 },
    transitionEnd: { display: "none" },
  },
};

/**
 * Builds a stable key so each profile-specific page instance can preserve its internal state.
 */
const instanceKeyOf = (page: PageKey, pid?: string) =>
  page === "home" || page === "scheduler" || page === "configuration"
    ? `${page}:${pid ?? "none"}`
    : page;

/**
 * Extracts the page identifier and profile id from a composite key.
 */
const parseInstanceKey = (k: string): [PageKey, string | undefined] => {
  if (k.includes(":")) {
    const [p, pid] = k.split(":");
    return [normalizePageKey(p), pid];
  }
  return [normalizePageKey(k), undefined];
};

/** Renders the main component. */
export const Main: React.FC = () => {
  const [selectedPage, setActivePage] = React.useState<PageKey>("home");
  const [pluginNavigationTarget, setPluginNavigationTarget] = React.useState<HTMLDivElement | null>(
    null
  );
  const activePage = normalizePageKey(selectedPage);
  useEffect(() => {
    const openPlugins = () => setActivePage("plugins");
    window.addEventListener(PLUGIN_OPEN_EVENT, openPlugins);
    return () => window.removeEventListener(PLUGIN_OPEN_EVENT, openPlugins);
  }, []);
  const { activeProfile, profiles, setActiveProfile } = useApp();
  const navigationHistory = useNavigationHistoryController();
  const lowPerformanceMode = useUISetting((settings) => settings.lowPerformanceMode);
  const activePid = activeProfile?.id;
  const currentKey = instanceKeyOf(activePage, activePid);

  useLayoutEffect(
    () =>
      navigationHistory.attach((view) => {
        if (view.page === "settings" || view.page === "plugins") {
          setActivePage(view.page);
          return true;
        }
        const profile = profiles.find((item) => item.id === view.profileId);
        if (!profile) return false;
        setActiveProfile(profile);
        setActivePage(view.page);
        return true;
      }),
    [navigationHistory, profiles, setActiveProfile]
  );

  useLayoutEffect(() => {
    navigationHistory.observe(
      activePage === "settings" || activePage === "plugins"
        ? { page: activePage }
        : activePid
          ? { page: activePage, profileId: activePid }
          : null,
      profiles.map((profile) => profile.id)
    );
  }, [navigationHistory, activePage, activePid, profiles]);

  const [seenKeys, setSeenKeys] = React.useState<string[]>(() =>
    activePid ? [instanceKeyOf("home", activePid)] : []
  );

  // Track every page/profile combination that has been rendered so components keep their local state.
  React.useEffect(() => {
    if (!activePid && activePage !== "settings" && activePage !== "plugins") return;
    setSeenKeys((prev) => (prev.includes(currentKey) ? prev : [...prev, currentKey]));
  }, [activePid, activePage, currentKey]);

  /**
   * Lazily instantiate the requested page while injecting the active profile id when applicable.
   */
  const renderPage = useCallback(
    (page: PageKey, pid?: string) => {
      switch (page) {
        case "home":
          return <HomePage profileId={pid} />;
        case "scheduler":
          return <SchedulerPage profileId={pid} setActivePage={setActivePage} />;
        case "configuration":
          return <ConfigurationPage profileId={pid} setActivePage={setActivePage} />;
        case "plugins":
          return (
            <Suspense fallback={null}>
              <PluginsPage setActivePage={setActivePage} sidebarTarget={pluginNavigationTarget} />
            </Suspense>
          );
        case "settings":
          return <SettingsPage />;
        default:
          return <HomePage profileId={pid} />;
      }
    },
    [pluginNavigationTarget]
  );

  if ((!activeProfile || !activePid) && activePage !== "settings" && activePage !== "plugins") {
    return (
      <MainLayout activePage={activePage} setActivePage={setActivePage}>
        {null}
      </MainLayout>
    );
  }

  const renderedKeys = seenKeys.includes(currentKey) ? seenKeys : [...seenKeys, currentKey];

  return (
    <MainLayout
      activePage={activePage}
      setActivePage={setActivePage}
      pluginNavigationRef={setPluginNavigationTarget}
    >
      <div className="relative flex-1 min-h-0 overflow-hidden h-[calc(100%-70px)] lg:h-full">
        {renderedKeys.map((instKey) => {
          const [page, pid] = parseInstanceKey(instKey);
          if (
            page !== "settings" &&
            page !== "plugins" &&
            !profiles.some((profile) => profile.id === pid)
          )
            return null;
          const isActive = instKey === currentKey;
          const pageContent = renderPage(page, pid ?? activePid);
          return (
            <motion.div
              key={instKey}
              className={
                (__WITH_ANDROID__
                  ? "absolute inset-0 overflow-y-auto scroll-embedded pr-2"
                  : "app-page-scroll absolute inset-0 overflow-y-auto scroll-embedded px-5 pb-3 pt-5 lg:px-8 lg:pb-6 lg:pt-6") +
                (page === "plugins" ? " xl:flex xl:flex-col xl:overflow-hidden" : "")
              }
              data-page={page}
              variants={lowPerformanceMode ? lowPerformanceVariants : variants}
              initial={isActive ? "show" : "hide"}
              animate={isActive ? "show" : "hide"}
              style={{ pointerEvents: isActive ? "auto" : "none" }}
              aria-hidden={!isActive}
            >
              {/* react-window must keep its layout and scroll effects mounted while hidden. */}
              {page === "home" ? (
                pageContent
              ) : (
                <PageActivity active={isActive} suspendDelayMs={lowPerformanceMode ? 0 : 200}>
                  {pageContent}
                </PageActivity>
              )}
            </motion.div>
          );
        })}
      </div>
    </MainLayout>
  );
};
/** Renders the initial page without clearing the startup shell to an empty Suspense fallback. */
const InitialPage = ({ onEnter }: { onEnter: () => void }) => {
  if (__WITH_TAURI__ && !__WITH_ANDROID__ && !__WITH_WEBUI__) {
    return (
      <StartupShellHandoff>
        <SetupPage onEnter={onEnter} />
      </StartupShellHandoff>
    );
  }
  return (
    <StartupShellHandoff>
      <LoadingPage />
    </StartupShellHandoff>
  );
};

/** Renders the wrapped app component. */
const WrappedApp: React.FC = () => {
  const [ready, setReady] = useState(false);
  const [setupFinished, setSetupFinished] = useState(
    !(__WITH_TAURI__ && !__WITH_ANDROID__ && !__WITH_WEBUI__)
  );
  const finishSetup = useCallback(() => setSetupFinished(true), []);
  const [hasReadyOnce, setHasReadyOnce] = useState(false);
  const [hideLoading, setHideLoading] = useState(false);
  const lowPerformanceMode = useUISetting((settings) => settings.lowPerformanceMode);
  const enableBAComet = useUISetting((settings) => settings.enableBAComet);
  const enableBACursors = useUISetting((settings) => settings.enableBACursors ?? true);
  useLayoutEffect(() => {
    if (hasReadyOnce) return;
    // Honor saved cursors while setup/authentication still owns the window.
    const root = document.documentElement;
    root.setAttribute("data-ba-cursors", enableBACursors ? "enabled" : "disabled");
    return () => root.removeAttribute("data-ba-cursors");
  }, [enableBACursors, hasReadyOnce]);

  useEffect(() => {
    if (ready && setupFinished) {
      setHasReadyOnce(true);
    }
  }, [ready, setupFinished]);

  useEffect(() => {
    document.documentElement.classList.toggle("low-performance-mode", lowPerformanceMode);
    return () => {
      document.documentElement.classList.remove("low-performance-mode");
    };
  }, [lowPerformanceMode]);

  useEffect(() => {
    if (lowPerformanceMode && hasReadyOnce) {
      setHideLoading(true);
    }
  }, [hasReadyOnce, lowPerformanceMode]);

  return (
    <MotionConfig reducedMotion={lowPerformanceMode ? "always" : "never"}>
      {enableBAComet && !lowPerformanceMode && <BAComet />}
      <GlobalContextMenu />

      {!hideLoading && (
        <motion.div
          initial={false}
          animate={{ opacity: hasReadyOnce ? 0 : 1 }}
          transition={{ duration: lowPerformanceMode ? 0 : 0.2 }}
          onAnimationComplete={(definition) => {
            if (hasReadyOnce && (definition as any).opacity === 0) {
              setHideLoading(true);
            }
          }}
          className="absolute inset-0 z-100"
        >
          <InitialPage onEnter={finishSetup} />
        </motion.div>
      )}

      <Suspense fallback={null}>
        <AppProvider setReady={setReady}>
          {hasReadyOnce && (
            <TauriSelfUpdateProvider>
              <TauriShortcutProvider>
                <GlobalAppearanceEffects />
                {__WITH_TAURI__ && <TauriServiceNotifier />}
                {__WITH_TAURI__ && <TauriScriptNotifier />}
                <DesktopTrayProvider>
                  <Main />
                </DesktopTrayProvider>
                <ConfigArchiveDropOverlay />
                {__WITH_WEBUI__ && !ready && <ReconnectingOverlay />}
                <Toaster />
              </TauriShortcutProvider>
            </TauriSelfUpdateProvider>
          )}
        </AppProvider>
      </Suspense>
    </MotionConfig>
  );
};

/** Renders the app component. */
const App: React.FC = () => {
  useEffect(() => {
    if (!__WITH_TAURI__ || __WITH_ANDROID__) return;
    let cancelled = false;
    const frame = requestAnimationFrame(() => requestAnimationFrame(() => {
      if (cancelled) return;
      void import("@/shared/TauriInvoke")
        .then(({ invoke }) => invoke<{ error?: string | null }>("tauri_client_update_ready"))
        .then((result) => {
          if (result?.error) {
            toast.error(i18n.t("update.tauriFailed"), {
              description: result.error,
              duration: Infinity,
            });
          }
        })
        .catch((error: unknown) => console.warn("[client-update] startup acknowledgement failed", error));
    }));
    return () => {
      cancelled = true;
      cancelAnimationFrame(frame);
    };
  }, []);
  useEffect(() => {
    document.documentElement.lang = i18n.language;
    /** Handles the on lang change interaction. */
    const onLangChange = (lng: string) => {
      document.documentElement.lang = lng;
    };
    i18n.on("languageChanged", onLangChange);
    return () => {
      i18n.off("languageChanged", onLangChange);
    };
  }, []);

  return (
    <ThemeProvider>
      <UISettingsProvider>
        <AboutBaasProvider>
          <ProfileActionsProvider>
            <WindowLayoutProvider>
              <NavigationHistoryProvider>
                <div className="app-window-frame flex h-full min-h-0 flex-col overflow-hidden text-foreground">
                  <WindowTitlebar />
                  <div className="app-workspace relative min-h-0 flex-1 overflow-hidden">
                    <WrappedApp />
                  </div>
                </div>
              </NavigationHistoryProvider>
            </WindowLayoutProvider>
          </ProfileActionsProvider>
        </AboutBaasProvider>
      </UISettingsProvider>
    </ThemeProvider>
  );
};

export default App;

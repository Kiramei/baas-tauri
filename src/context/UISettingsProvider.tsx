import React, {
  createContext,
  ReactNode,
  useContext,
  useMemo,
  useState,
  useSyncExternalStore,
} from "react";

import type { UISettings } from "@/types/app";
import StorageUtil from "@/shared/StorageManager.ts";
import { normalizeWorkspaceZoom } from "@/shared/ViewActions";
import { readLegacyAppearance } from "@/shared/LegacyAppearance";
import i18n from "i18next";
import { toast } from "sonner";

interface UISettingsContextType {
  uiSettings: UISettings;
  setUiSettings: React.Dispatch<React.SetStateAction<UISettings>>;
}

interface UISettingsStore {
  getSnapshot: () => UISettings;
  subscribe: (listener: () => void) => () => void;
  set: React.Dispatch<React.SetStateAction<UISettings>>;
  attach: () => void;
  detach: () => void;
}

const DEFAULT_UI_SETTINGS: UISettings = {
  lang: "",
  theme: "system",
  themeColor: "#1a1c1f",
  backgroundImageBase64: null,
  backgroundImageOpacity: 0.18,
  zoomScale: 100,
  scrollToEnd: true,
  assetsDisplay: true,
  enableBAComet: false,
  enableBACursors: true,
  lowPerformanceMode: false,
  windowAcrylic: true,
  enableSystemNotifications: true,
  minimizeToTray: false,
  idleAutoUpdate: true,
  autoEnterAfterInstall: true,
  schedulerSortMode: "default",
  applicationShortcuts: {},
  remoteSettings: {
    streamPlayer: "mse",
    enableSafeStream: true,
    maxWidth: 1280,
    maxHeight: 720,
    maxFPS: 60,
    iFrameRate: 10,
    bitRate: 7340032,
    showStatus: false,
  },
};

const ANDROID_ZOOM_MIGRATION_KEY = "baasAndroidCompactZoomV1";
const ANDROID_TOUCH_LAYOUT_MIGRATION_KEY = "baasAndroidTouchLayoutV2";

const loadInitialSettings = (): UISettings => {
  const stored = StorageUtil.get("uiSettings") as UISettings | null;
  let settings: UISettings = {
    ...DEFAULT_UI_SETTINGS,
    ...(stored ?? {}),
    windowAcrylic:
      typeof stored?.windowAcrylic === "boolean"
        ? stored.windowAcrylic
        : DEFAULT_UI_SETTINGS.windowAcrylic,
    legacyAppearance: stored?.legacyAppearance
      ? readLegacyAppearance(stored.legacyAppearance)
      : undefined,
    zoomScale: normalizeWorkspaceZoom(stored?.zoomScale),
    // Migrate the former default accent, preserving all explicitly customized
    // colors and other appearance preferences.
    themeColor:
      typeof stored?.themeColor !== "string" ||
      !stored.themeColor ||
      stored.themeColor.toLowerCase() === "#0891b2"
        ? DEFAULT_UI_SETTINGS.themeColor
        : stored.themeColor,
    remoteSettings: {
      ...DEFAULT_UI_SETTINGS.remoteSettings,
      ...(stored?.remoteSettings ?? {}),
    },
  };
  if (__WITH_ANDROID__ && StorageUtil.get(ANDROID_TOUCH_LAYOUT_MIGRATION_KEY) !== true) {
    if (StorageUtil.get(ANDROID_ZOOM_MIGRATION_KEY) === true && settings.zoomScale === 80) {
      settings = { ...settings, zoomScale: 100 };
    }
    StorageUtil.set(ANDROID_TOUCH_LAYOUT_MIGRATION_KEY, true);
  }
  if (
    !stored ||
    settings.zoomScale !== stored.zoomScale ||
    settings.themeColor !== stored.themeColor
  )
    StorageUtil.set("uiSettings", settings);
  return settings;
};

export const createUISettingsStore = (): UISettingsStore => {
  let settings = loadInitialSettings();
  const listeners = new Set<() => void>();
  let persistTimer: ReturnType<typeof setTimeout> | null = null;
  const flush = () => {
    if (!__WITH_TAURI__) return;
    if (persistTimer !== null) clearTimeout(persistTimer);
    persistTimer = null;
    StorageUtil.set("uiSettings", settings);
  };
  const schedulePersist = () => {
    if (persistTimer !== null) return;
    persistTimer = setTimeout(flush, 150);
  };
  return {
    getSnapshot: () => settings,
    subscribe: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    set: (update) => {
      let next = typeof update === "function" ? update(settings) : update;
      if (Object.is(next, settings)) return;
      const zoomScale = normalizeWorkspaceZoom(next.zoomScale, settings.zoomScale);
      if (next.zoomScale !== zoomScale) next = { ...next, zoomScale };
      // A large background can exceed the browser quota. Reject that entire
      // update before publishing it so existing appearance and preferences survive.
      if (!__WITH_TAURI__ && !StorageUtil.trySet("uiSettings", next)) {
        toast.error(i18n.t("settings.ui.storageFailed"));
        return;
      }
      settings = next;
      if (__WITH_TAURI__) schedulePersist();
      listeners.forEach((listener) => listener());
    },
    attach: () => window.addEventListener("pagehide", flush),
    detach: () => {
      window.removeEventListener("pagehide", flush);
      flush();
    },
  };
};

const UISettingsStoreContext = createContext<UISettingsStore | undefined>(undefined);

const useUISettingsStore = () => {
  const store = useContext(UISettingsStoreContext);
  if (!store) throw new Error("useUISettings must be used within a UISettingsProvider");
  return store;
};

/** Provides a stable store so settings updates only render subscribed consumers. */
export const UISettingsProvider: React.FC<{ children: ReactNode }> = ({ children }) => {
  const [store] = useState(createUISettingsStore);
  React.useEffect(() => {
    store.attach();
    return () => store.detach();
  }, [store]);

  return (
    <UISettingsStoreContext.Provider value={store}>{children}</UISettingsStoreContext.Provider>
  );
};

/** Subscribes to the complete settings object for editor surfaces. */
export const useUISettings = (): UISettingsContextType => {
  const store = useUISettingsStore();
  const uiSettings = useSyncExternalStore(store.subscribe, store.getSnapshot, store.getSnapshot);
  return useMemo(() => ({ uiSettings, setUiSettings: store.set }), [store.set, uiSettings]);
};

/** Subscribes a component to the smallest settings slice it renders. */
export const useUISetting = <T,>(selector: (settings: UISettings) => T): T => {
  const store = useUISettingsStore();
  const getSelectedSnapshot = () => selector(store.getSnapshot());
  return useSyncExternalStore(store.subscribe, getSelectedSnapshot, getSelectedSnapshot);
};

/** Returns the stable settings dispatcher without subscribing to settings changes. */
export const useSetUISettings = () => useUISettingsStore().set;

export { DEFAULT_UI_SETTINGS };

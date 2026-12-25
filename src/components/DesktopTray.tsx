import {
  createContext,
  useContext,
  useEffect,
  useEffectEvent,
  useState,
  type ReactNode,
} from "react";
import { listen } from "@tauri-apps/api/event";
import { toast } from "sonner";
import { useUISettings } from "@/context/UISettingsProvider";
import { useTauriSelfUpdate } from "@/context/TauriSelfUpdateProvider";
import { IDLE_UPDATE_RESUME_KEY } from "@/shared/IdleUpdateState";
import { flushLightweightEdits } from "@/shared/LightweightMode";
import StorageUtil from "@/shared/StorageManager";
import { invoke } from "@/shared/TauriInvoke";
import { useAppTranslation } from "@/shared/useAppTranslation";
import { useWebSocketStore, waitForPendingSyncPatches } from "@/store/WebsocketStore";
import { SettingsRow, SettingsSelect } from "@/components/settings/SettingsControls";
import CButton from "@/components/ui/CButton";

const TrayContext = createContext<(() => void) | null>(null);
const delays = [1, 5, 10, 30];

export function DesktopTrayProvider({ children }: { children: ReactNode }) {
  const { uiSettings } = useUISettings();
  const { updating } = useTauriSelfUpdate();
  const [available, setAvailable] = useState(false);
  const { minimizeToTray = false, lightweightDelay } = uiSettings;

  useEffect(() => {
    if (!__WITH_TAURI__ || __WITH_ANDROID__) return;
    void invoke<boolean>("set_minimize_to_tray", {
      enabled: minimizeToTray,
      lightweightDelay,
    }).then(setAvailable, console.error);
  }, [minimizeToTray, lightweightDelay]);

  const enter = async (generation?: number) => {
    const runtime = useWebSocketStore.getState();
    if (
      !available ||
      updating ||
      !runtime._client_data_ready ||
      runtime._auth_phase !== "authenticated" ||
      StorageUtil.get(IDLE_UPDATE_RESUME_KEY) ||
      document.querySelector('[role="dialog"][aria-modal="true"], [role="alertdialog"]')
    )
      return;
    try {
      // Closing a native WebView does not guarantee a pagehide event or a final timer tick.
      if (!(await flushLightweightEdits())) return;
      await Promise.all([
        StorageUtil.setDurable("uiSettings", uiSettings),
        waitForPendingSyncPatches(),
      ]);
      if (runtime.connections.sync !== useWebSocketStore.getState().connections.sync) return;
      await invoke("enter_lightweight_mode", { generation });
    } catch (error) {
      toast.error(String(error));
    }
  };
  const onRequest = useEffectEvent(enter);
  useEffect(() => {
    if (!__WITH_TAURI__ || __WITH_ANDROID__) return;
    const unlisten = listen<number>(
      "desktop://lightweight",
      ({ payload }) => void onRequest(payload)
    );
    return () => {
      void unlisten.then((stop) => stop());
    };
  }, []);

  return (
    <TrayContext.Provider value={available ? () => void enter() : null}>
      {children}
    </TrayContext.Provider>
  );
}

export function LightweightSettings() {
  const enter = useContext(TrayContext);
  const { uiSettings, setUiSettings } = useUISettings();
  const { t } = useAppTranslation();
  return (
    <>
      <SettingsRow
        label={t("settings.lightweight.title")}
        description={
          enter ? t("settings.lightweight.description") : t("settings.lightweight.noTray")
        }
      >
        <CButton
          type="button"
          variant="secondary"
          className="h-8 px-3 py-0"
          disabled={!enter}
          onClick={enter ?? undefined}
        >
          {t("settings.lightweight.enter")}
        </CButton>
      </SettingsRow>
      <SettingsSelect
        label={t("settings.lightweight.automatic")}
        description={t("settings.lightweight.delayHint")}
        disabled={!enter}
        value={String(uiSettings.lightweightDelay ?? "off")}
        onChange={(value) =>
          setUiSettings((settings) => ({
            ...settings,
            lightweightDelay: value === "off" ? undefined : Number(value),
          }))
        }
        options={[
          { value: "off", label: t("settings.lightweight.manual") },
          { value: "0", label: t("settings.lightweight.immediate") },
          ...delays.map((minutes) => ({
            value: String(minutes),
            label: t("settings.lightweight.minutes", { minutes }),
          })),
        ]}
      />
    </>
  );
}

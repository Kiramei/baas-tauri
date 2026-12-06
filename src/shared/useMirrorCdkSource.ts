import { useEffect, useState } from "react";
import { toast } from "sonner";
import { useAppTranslation } from "./useAppTranslation";
import { invoke } from "./TauriInvoke";
import { saveLocalMirrorCdk, type MirrorCdkConfig } from "./MirrorCdk";

export function useMirrorCdkSource(
  remote: Record<string, unknown>,
  remoteChannel: string,
  setSource: (method: string) => void,
  onDesktopChange?: () => void
) {
  const { t } = useAppTranslation();
  const desktop = __WITH_TAURI__ && !__WITH_ANDROID__;
  const [local, setLocal] = useState<NonNullable<MirrorCdkConfig["general"]> | null>(null);
  const [busy, setBusy] = useState(false);
  const [changing, setChanging] = useState(false);
  useEffect(() => {
    if (!__WITH_TAURI__) return;
    let active = true;
    void invoke<{ config: MirrorCdkConfig }>("updater_get_startup_state").then(
      ({ config }) => {
        if (active) setLocal(config.general ?? {});
      },
      () => {
        if (active) {
          setLocal({});
          toast.error(t("mirrorc.cdk.requestFailed"));
        }
      }
    );
    return () => {
      active = false;
    };
  }, [t]);

  const configured = __WITH_TAURI__
    ? local?.mirrorc_cdk_configured === true
    : Boolean(remote.mirrorcCdkConfigured ?? remote.mirrorc_cdk_configured);
  const channel = desktop ? (local?.channel ?? remoteChannel) : remoteChannel;
  const active = configured && channel === "stable";
  const method = desktop
    ? (local?.backend_update_source ?? "auto")
    : active
      ? "mirrorc"
      : String(remote.updateMethod === "mirrorc" ? "github" : (remote.updateMethod ?? "github"));
  const disabled = busy || changing || (__WITH_TAURI__ && local === null);
  const saveDesktop = async (request: {
    channel?: string;
    backendUpdateSource?: string;
    mirrorcCdk?: string;
  }) => {
    const config = await invoke<MirrorCdkConfig>("updater_update_config", { request });
    setLocal(config.general ?? {});
    onDesktopChange?.();
  };
  const changeMethod = async (value: string) => {
    if (disabled || value === method) return;
    setChanging(true);
    try {
      if (desktop) {
        await saveDesktop({ backendUpdateSource: value });
      } else {
        if (__WITH_TAURI__ && active && value !== "mirrorc") {
          setLocal({ mirrorc_cdk_configured: await saveLocalMirrorCdk("") });
        }
        setSource(value);
      }
    } catch {
      toast.error(t("mirrorc.cdk.requestFailed"));
    } finally {
      setChanging(false);
    }
  };
  const changeKey = async (value: string) => {
    if (desktop) {
      await saveDesktop({
        mirrorcCdk: value,
        backendUpdateSource: !value && method === "mirrorc" ? "auto" : method,
      });
      return;
    }
    const saved = await saveLocalMirrorCdk(value);
    setLocal({ mirrorc_cdk_configured: saved });
    // The local updater uses the credential for the stable package. Keep the
    // configured Git source available for Dev, OCR and later fallback.
    if (!saved && remote.updateMethod === "mirrorc") setSource("github");
  };
  const changeChannel = async (value: string) => {
    if (disabled || value === channel) return;
    setChanging(true);
    try {
      await saveDesktop({
        channel: value,
        ...(value === "dev" && method === "mirrorc" ? { backendUpdateSource: "auto" } : {}),
      });
    } catch (error) {
      toast.error(String(error ?? t("version.checkError")));
    } finally {
      setChanging(false);
    }
  };
  return {
    channel,
    configured,
    active,
    method,
    disabled,
    setBusy,
    changeMethod,
    changeKey,
    changeChannel,
  };
}

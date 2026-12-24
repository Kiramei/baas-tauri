import React, { useMemo } from "react";
import {
  ConfigurationGroup,
  ConfigurationInput,
  ConfigurationRow,
  ConfigurationSelect,
  ConfigurationToggle,
} from "@/components/configuration/ConfigurationControls";
import { useAppTranslation } from "@/shared/useAppTranslation";
import { useWebSocketStore } from "@/store/WebsocketStore";
import { useConfigurationDraft } from "@/shared/useConfigurationDraft";

import { serverMap } from "@/shared/GlobalUtilities";
import { scriptMethodOptions } from "@/shared/ScriptMethods";
import { isPcServer, supportsPcServers } from "@/shared/serverOptions";
import { PC_DEFAULT_METHODS, pcMethodOptions, validPcMethods } from "@/shared/PcProfiles";

interface ScriptConfigProps {
  profileId: string;
  onClose: () => void;
}
interface Draft {
  screenshot_interval: string;
  autostart: boolean;
  then: string;
  screenshot_method: string;
  control_method: string;
  android_global_ocr_language?: string;
}
const ANDROID_LOCAL_METHOD = "android_local";

const ScriptConfig: React.FC<ScriptConfigProps> = ({ profileId }) => {
  const { t } = useAppTranslation();
  const staticConfig = useWebSocketStore((state) => state.staticStore);
  const settings = useWebSocketStore((state) => state.configStore[profileId]);
  const pcProfile = isPcServer(settings.server);
  const pcAvailable = supportsPcServers();
  // Older backends do not publish this profile field.
  const showGameLanguage =
    __WITH_ANDROID__ &&
    !pcProfile &&
    serverMap[settings.server] === "Global" &&
    typeof settings.android_global_ocr_language === "string";
  const initial = useMemo<Draft>(
    () => ({
      screenshot_interval: String(settings.screenshot_interval ?? "0.3"),
      autostart: settings.autostart,
      then: settings.then,
      screenshot_method: __WITH_ANDROID__ ? ANDROID_LOCAL_METHOD : settings.screenshot_method,
      control_method: __WITH_ANDROID__ ? ANDROID_LOCAL_METHOD : settings.control_method,
      ...(showGameLanguage && {
        android_global_ocr_language: settings.android_global_ocr_language,
      }),
    }),
    [settings, showGameLanguage]
  );
  const [draft, setDraft] = useConfigurationDraft(profileId, "script", initial, {
    serialize: (value) => {
      if (
        !value.screenshot_interval.trim() ||
        !Number.isFinite(Number(value.screenshot_interval)) ||
        Number(value.screenshot_interval) < 0.1
      )
        return null;
      const { screenshot_method, control_method, ...common } = value;
      return __WITH_ANDROID__ ? common : { ...common, screenshot_method, control_method };
    },
  });
  const change =
    <K extends keyof Draft>(key: K) =>
    (value: Draft[K]) =>
      setDraft((previous) => ({ ...previous, [key]: value }));

  const methodCopy: Record<string, { label: string; screenshot: string; control?: string }> = {
    adb: {
      label: "ADB",
      screenshot: t("configurationMethods.adbScreenshot"),
      control: t("configurationMethods.adbControl"),
    },
    nemu: {
      label: "Nemu",
      screenshot: t("configurationMethods.nemuScreenshot"),
      control: t("configurationMethods.nemuControl"),
    },
    uiautomator2: {
      label: "uiautomator2",
      screenshot: t("configurationMethods.uiautomator2Screenshot"),
      control: t("configurationMethods.uiautomator2Control"),
    },
    scrcpy: {
      label: "scrcpy",
      screenshot: t("configurationMethods.scrcpyScreenshot"),
      control: t("configurationMethods.scrcpyControl"),
    },
    mss: {
      label: "MSS",
      screenshot: t("configurationMethods.mssScreenshot"),
    },
    pyautogui: {
      label: "PyAutoGUI",
      screenshot: t("configurationMethods.pyautoguiScreenshot"),
      control: t("configurationMethods.pyautoguiControl"),
    },
  };
  const methodOptions = (methods: unknown, selected: string, kind: "screenshot" | "control") => {
    const options = pcProfile
      ? pcMethodOptions(selected, kind, pcAvailable)
      : scriptMethodOptions(methods, selected, __WITH_WEBUI__, pcAvailable);
    return options.map((option) => ({
      ...option,
      label: methodCopy[option.value]?.label ?? option.value,
    }));
  };

  return (
    <div className="space-y-7">
      <ConfigurationGroup title={t("script")}>
        <ConfigurationToggle
          label={t("script.autostart")}
          description={t("configurationHelp.scriptAutostart")}
          checked={draft.autostart}
          onChange={change("autostart")}
        />
        {showGameLanguage && (
          <ConfigurationSelect
            label={t("script.globalGameLanguage")}
            description={t("configurationHelp.globalGameLanguage")}
            value={draft.android_global_ocr_language ?? "auto"}
            onChange={change("android_global_ocr_language")}
            options={[
              { label: t("script.detectGameLanguage"), value: "auto" },
              { label: t("language.traditionalChinese"), value: "zh-tw" },
              { label: t("language.korean"), value: "ko-kr" },
              { label: t("language.english"), value: "en-us" },
            ]}
          />
        )}
        {!__WITH_WEBUI__ && (
          <ConfigurationSelect
            label={t("script.then")}
            description={t("configurationHelp.scriptThen")}
            value={draft.then}
            onChange={change("then")}
            options={[
              { label: t("script.doNothing"), value: "无动作" },
              { label: t("script.exitBaas"), value: "退出 Baas" },
              { label: t("script.exitEmu"), value: "退出 模拟器" },
              { label: t("script.exitBoth"), value: "退出 Baas 和 模拟器" },
              { label: t("script.shutdown"), value: "关机" },
            ]}
          />
        )}
      </ConfigurationGroup>
      <ConfigurationGroup
        title={__WITH_ANDROID__ ? t("script.screenshotInterval") : t("script.screenshotMethod")}
      >
        {pcProfile && (
          <ConfigurationRow
            label={t("server.pcGameWindow")}
            description={pcAvailable ? t("server.pcMethodsHelp") : t("server.pcWindowsOnly")}
          >
            {pcAvailable && !validPcMethods(draft.screenshot_method, draft.control_method) && (
              <button
                type="button"
                className="configuration-action"
                onClick={() => setDraft((current) => ({ ...current, ...PC_DEFAULT_METHODS }))}
              >
                {t("server.pcRecommendedMethods")}
              </button>
            )}
          </ConfigurationRow>
        )}
        {pcProfile &&
          pcAvailable &&
          !validPcMethods(draft.screenshot_method, draft.control_method) && (
            <p role="alert" className="px-4 py-3 text-sm text-destructive">
              {t("server.pcInvalidMethods")}
            </p>
          )}
        <ConfigurationInput
          type="number"
          label={t("script.screenshotInterval")}
          description={t("configurationHelp.screenshotInterval")}
          value={draft.screenshot_interval}
          onChange={(event) => change("screenshot_interval")(event.target.value)}
          min={0.1}
          step={0.1}
          placeholder="1.0"
        />
        {!__WITH_ANDROID__ && (
          <>
            <ConfigurationSelect
              label={t("script.screenshotMethod")}
              description={
                methodCopy[draft.screenshot_method]?.screenshot ??
                t("configurationHelp.screenshotMethod")
              }
              value={draft.screenshot_method}
              disabled={pcProfile && !pcAvailable}
              onChange={change("screenshot_method")}
              options={methodOptions(
                staticConfig.screenshot_methods,
                draft.screenshot_method,
                "screenshot"
              )}
            />
            <ConfigurationSelect
              label={t("script.controlMethod")}
              description={
                methodCopy[draft.control_method]?.control ?? t("configurationHelp.controlMethod")
              }
              value={draft.control_method}
              disabled={pcProfile && !pcAvailable}
              onChange={change("control_method")}
              options={methodOptions(staticConfig.control_methods, draft.control_method, "control")}
            />
          </>
        )}
      </ConfigurationGroup>
    </div>
  );
};
export default ScriptConfig;

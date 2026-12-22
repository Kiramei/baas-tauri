import React, { useCallback } from "react";
import type { Dispatch, SetStateAction } from "react";
import { useAppTranslation } from "@/shared/useAppTranslation";
import { i18nKey } from "@/shared/I18nKeys";
import { useWebSocketStore } from "@/store/WebsocketStore";
import { FormInput } from "@/components/ui/FormInput";
import { FormSelect } from "@/components/ui/FormSelect";
import SwitchButton from "@/components/ui/SwitchButton";
import { useConfigurationWorkspace } from "@/shared/useConfigurationWorkspace";
import type { ConfigurationSection } from "@/shared/ConfigurationSections";
import type { PageKey } from "@/types/app";
import {
  RELATED_SETTINGS,
  type RelatedFieldKind,
  type RelatedSettingItem,
} from "./relatedSettingsData";

interface RelatedSettingsProps {
  profileId?: string;
  funcName: string;
  onClose: () => void;
  setActivePage?: Dispatch<SetStateAction<PageKey>>;
}

type ConfigSnapshot = Record<string, unknown>;

const parseValue = (kind: RelatedFieldKind, raw: string): unknown => {
  const text = raw.trim();
  if (kind === "text") return raw;
  if (kind === "int") {
    if (!/^-?\d+$/.test(text)) return undefined;
    const value = Number(text);
    return Number.isSafeInteger(value) ? value : undefined;
  }
  if (!text) return undefined;
  const value = Number(text);
  return Number.isFinite(value) ? value : undefined;
};

/**
 * "相关设置" section shown in the scheduler task dialog: scalar settings linked
 * to the selected task are edited inline; complex ones jump to Configuration.
 */
const RelatedSettings: React.FC<RelatedSettingsProps> = ({
  profileId,
  funcName,
  onClose,
  setActivePage,
}) => {
  const { t } = useAppTranslation();
  const settings = useWebSocketStore((state) =>
    profileId ? state.configStore[profileId] : undefined
  ) as ConfigSnapshot | undefined;
  const { select, search } = useConfigurationWorkspace(profileId);
  const items: RelatedSettingItem[] = RELATED_SETTINGS[funcName] ?? [
    { kind: "note", label: "relatedSettings.none" },
  ];

  const save = useCallback(
    (key: string, value: unknown) => {
      if (!profileId) return;
      useWebSocketStore.getState().modify(`${profileId}::config`, { [key]: value }, true);
    },
    [profileId]
  );

  const jump = useCallback(
    (section: ConfigurationSection) => {
      search("");
      select(section);
      onClose();
      setActivePage?.("configuration");
    },
    [onClose, search, select, setActivePage]
  );

  const renderItem = (item: RelatedSettingItem, index: number) => {
    if (item.kind === "note") {
      return (
        <p key={`note-${index}`} className="text-xs text-muted-foreground">
          {t(i18nKey(item.label))}
        </p>
      );
    }
    if (item.kind === "jump") {
      return (
        <div key={`jump-${index}`} className="flex items-center justify-between gap-2 text-sm">
          <span className="min-w-0">{t(i18nKey(item.label))}</span>
          <button
            type="button"
            className="shrink-0 rounded-md border border-border px-2 py-1 text-xs font-medium hover:bg-accent"
            onClick={() => jump(item.section)}
          >
            {t("relatedSettings.jump")}
          </button>
        </div>
      );
    }
    if (!settings || !Object.hasOwn(settings, item.key)) return null;
    const current = settings[item.key];
    if (item.kind === "select") {
      return (
        <FormSelect
          key={`select-${item.key}`}
          label={t(i18nKey(item.label))}
          value={String(current ?? "")}
          onChange={(value) => save(item.key, value)}
          options={item.options.map((option) => ({
            value: option.value,
            label: t(i18nKey(option.label)),
          }))}
        />
      );
    }
    if (item.type === "bool") {
      return (
        <SwitchButton
          key={`bool-${item.key}`}
          className="w-full"
          label={t(i18nKey(item.label))}
          checked={Boolean(current)}
          onChange={(checked) => save(item.key, checked)}
        />
      );
    }
    return (
      <FormInput
        key={`field-${item.key}`}
        label={t(i18nKey(item.label))}
        defaultValue={current === undefined || current === null ? "" : String(current)}
        inputMode={item.type === "text" ? undefined : "decimal"}
        onBlur={(event) => {
          const parsed = parseValue(item.type, event.target.value);
          if (parsed === undefined) return;
          if (String(parsed) === String(current)) return;
          save(item.key, parsed);
        }}
        onKeyDown={(event) => {
          if (event.key === "Enter") event.currentTarget.blur();
        }}
      />
    );
  };

  return (
    <section className="space-y-2 rounded-md border border-border p-3">
      <h3 className="text-sm font-semibold">{t("relatedSettings.title")}</h3>
      <div className="grid grid-cols-1 gap-2 lg:grid-cols-2">
        {items.map((item, index) => renderItem(item, index))}
      </div>
    </section>
  );
};

export default RelatedSettings;

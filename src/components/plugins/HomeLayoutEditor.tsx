import { Reorder, useDragControls } from "framer-motion";
import { ArrowDown, ArrowUp, GripVertical } from "lucide-react";
import { SettingsToggle } from "@/components/settings/SettingsControls";
import { useAppTranslation } from "@/shared/useAppTranslation";
import { homeLayout, jsonRecord, moveHomeSection, type HomeSection } from "@/shared/PluginTools";
import type { JsonValue } from "@/shared/Plugins";

export default function HomeLayoutEditor({
  value,
  onChange,
  disabled = false,
}: {
  value: JsonValue;
  onChange: (value: JsonValue) => void;
  disabled?: boolean;
}) {
  const { t } = useAppTranslation();
  const layout = homeLayout(value);
  const labels: Record<HomeSection, string> = {
    shortcuts: t("plugins.homeEditor.shortcuts"),
    assets: t("plugins.homeEditor.assets"),
    tasks: t("plugins.homeEditor.tasks"),
    logs: t("plugins.homeEditor.logs"),
  };
  const update = (patch: Record<string, JsonValue>) => {
    if (!disabled) onChange({ ...jsonRecord(value), ...layout, ...patch });
  };
  const move = (from: number, to: number) =>
    update({ section_order: moveHomeSection(layout.section_order, from, to) });

  return (
    <fieldset
      disabled={disabled}
      className="settings-block"
      aria-label={t("plugins.homeEditor.title")}
    >
      <p className="text-sm leading-6 text-muted-foreground">
        {t("plugins.homeEditor.description")}
      </p>
      <p className="text-xs leading-5 text-muted-foreground">{t("plugins.homeEditor.orderHint")}</p>
      <Reorder.Group
        as="ol"
        axis="y"
        values={layout.section_order}
        onReorder={(section_order) => update({ section_order })}
        className="min-w-0"
        aria-label={t("plugins.homeEditor.title")}
      >
        {layout.section_order.map((section, index) => (
          <HomeLayoutRow
            key={section}
            section={section}
            label={labels[section]}
            checked={section === "logs" || layout[`${section}_visible`]}
            disabled={disabled}
            first={index === 0}
            last={index === layout.section_order.length - 1}
            onMove={(direction) => move(index, index + direction)}
            onChange={(visible) => update({ [`${section}_visible`]: visible })}
          />
        ))}
      </Reorder.Group>
      <SettingsToggle
        label={t("plugins.homeEditor.showEditEntry")}
        checked={layout.show_edit_entry}
        onChange={(show_edit_entry) => update({ show_edit_entry })}
      />
    </fieldset>
  );
}

function HomeLayoutRow({
  section,
  label,
  checked,
  disabled,
  first,
  last,
  onMove,
  onChange,
}: {
  section: HomeSection;
  label: string;
  checked: boolean;
  disabled: boolean;
  first: boolean;
  last: boolean;
  onMove: (direction: -1 | 1) => void;
  onChange: (visible: boolean) => void;
}) {
  const { t } = useAppTranslation();
  const drag = useDragControls();
  return (
    <Reorder.Item
      as="li"
      value={section}
      dragListener={false}
      dragControls={drag}
      className="settings-block relative"
      data-home-layout-section={section}
    >
      <div className="flex min-w-0 items-center justify-between gap-2">
        <span className="settings-label flex min-w-0 items-center gap-2">
          <span
            className={`grid size-7 shrink-0 touch-none place-items-center text-muted-foreground ${disabled ? "" : "cursor-grab active:cursor-grabbing"}`}
            data-home-layout-handle
            onPointerDown={(event) => {
              if (!disabled && event.button === 0) drag.start(event);
            }}
          >
            <GripVertical className="size-4" aria-hidden="true" />
          </span>
          <span className="min-w-0 break-words">{label}</span>
        </span>
        <div className="flex shrink-0 items-center">
          {([-1, 1] as const).map((direction) => {
            const moveLabel =
              direction < 0
                ? t("plugins.homeEditor.moveUp", { section: label })
                : t("plugins.homeEditor.moveDown", { section: label });
            const Icon = direction < 0 ? ArrowUp : ArrowDown;
            return (
              <button
                key={direction}
                type="button"
                aria-label={moveLabel}
                title={moveLabel}
                disabled={disabled || (direction < 0 ? first : last)}
                onClick={() => onMove(direction)}
                className="grid size-8 place-items-center rounded-lg text-muted-foreground hover:bg-sidebar-accent hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring disabled:opacity-30"
              >
                <Icon className="size-4" aria-hidden="true" />
              </button>
            );
          })}
        </div>
      </div>
      {section === "logs" ? (
        <p className="pb-1 text-xs text-muted-foreground">
          {t("plugins.homeEditor.logsAlwaysVisible")}
        </p>
      ) : (
        <SettingsToggle
          label={t("plugins.homeEditor.showSection", { section: label })}
          checked={checked}
          onChange={onChange}
        />
      )}
    </Reorder.Item>
  );
}

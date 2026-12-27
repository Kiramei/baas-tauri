import { Download, Image, Map as MapIcon, Palette, Power, Puzzle } from "lucide-react";
import { LEGACY_APPEARANCE_ID } from "@/shared/LegacyAppearance";
import { useAppTranslation } from "@/shared/useAppTranslation";
import { FormSelect } from "@/components/ui/FormSelect";
import { SearchInput } from "@/components/ui/SearchInput";
import { IconTooltip } from "@/components/ui/Tooltip";
import { WorkspaceNavigationItem } from "./WorkspaceNavigationItem";
import { AUTO_PUSH_PLUGIN_ID } from "@/features/autoPushSettings";
import { RESTORE_ARTWORK_PLUGIN_ID } from "@/components/plugins/RestoreArtworkPlugin";

const pluginIcons = new Map([
  [AUTO_PUSH_PLUGIN_ID, MapIcon],
  [RESTORE_ARTWORK_PLUGIN_ID, Image],
  [LEGACY_APPEARANCE_ID, Palette],
]);

interface PluginNavigationEntry {
  id: string;
  name: string;
  installable?: boolean;
  enablement?: { checked: boolean; disabled: boolean };
}

export function PluginNavigation({
  plugins,
  selected,
  query,
  onQueryChange,
  onSelect,
  onToggle,
  compact = false,
}: {
  plugins: readonly PluginNavigationEntry[];
  selected: string;
  query: string;
  onQueryChange: (query: string) => void;
  onSelect: (id: string) => void;
  onToggle: (id: string) => void;
  compact?: boolean;
}) {
  const { t } = useAppTranslation();
  const catalogLabel = t("plugins.catalog");
  const enableSwitch = (entry?: PluginNavigationEntry) => {
    if (entry?.installable && !compact)
      return (
        <button
          type="button"
          className="grid h-8 w-9 shrink-0 cursor-pointer place-items-center rounded-md text-muted-foreground hover:bg-foreground/7 hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
          title={t("plugins.legacy.notInstalled")}
          aria-label={t("plugins.legacy.view")}
          onClick={() => onSelect(entry.id)}
        >
          <Download size={16} aria-hidden="true" />
        </button>
      );
    if (!entry?.enablement) return null;
    const { checked, disabled } = entry.enablement;
    return (
      <IconTooltip
        content={checked ? t("plugins.disable") : t("plugins.enable")}
        side={compact ? "top" : "right"}
      >
        <button
          type="button"
          role="switch"
          aria-label={entry.name}
          aria-checked={checked}
          aria-disabled={disabled || undefined}
          className="group/plugin-toggle grid h-8 w-9 shrink-0 cursor-pointer place-items-center rounded-md outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring/40 aria-disabled:cursor-not-allowed aria-disabled:opacity-40"
          onClick={() => {
            if (!disabled) onToggle(entry.id);
          }}
        >
          <span
            aria-hidden="true"
            className={`grid size-6 place-items-center rounded-md transition-colors ${
              checked
                ? "bg-[var(--control-checked)]/12 text-blue-700 group-hover/plugin-toggle:bg-[var(--control-checked)]/20 dark:text-blue-300"
                : "text-muted-foreground group-hover/plugin-toggle:bg-foreground/7 group-hover/plugin-toggle:text-foreground"
            }`}
          >
            <Power size={15} strokeWidth={1.8} />
          </span>
        </button>
      </IconTooltip>
    );
  };

  return (
    <div
      className={
        compact
          ? "min-w-0 space-y-3"
          : "flex min-h-0 min-w-0 w-full flex-1 flex-col gap-3 px-1 pb-3 pt-1"
      }
    >
      <SearchInput
        value={query}
        onChange={(event) => onQueryChange(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === "Enter" && !event.nativeEvent.isComposing && selected) {
            event.preventDefault();
            onSelect(selected);
          }
        }}
        placeholder={t("plugins.search")}
        autoComplete="off"
        containerClassName="shrink-0 [&>svg]:size-4"
        className="pl-9"
      />
      {plugins.length === 0 ? (
        <p role="status" className="px-3 py-2 text-sm text-muted-foreground">
          {query ? t("plugins.noResults") : t("plugins.empty")}
        </p>
      ) : compact ? (
        <div className="flex min-w-0 items-center gap-1">
          <FormSelect
            className="min-w-0 flex-1"
            value={selected}
            onChange={onSelect}
            options={plugins.map(({ id, name }) => ({ value: id, label: name }))}
            ariaLabel={catalogLabel}
          />
          {enableSwitch(plugins.find(({ id }) => id === selected))}
        </div>
      ) : (
        <nav
          className="min-h-0 min-w-0 flex-1 space-y-1 overflow-x-hidden overflow-y-auto overscroll-contain"
          aria-label={catalogLabel}
          data-plugin-list-scroll
        >
          {plugins.map((entry) => {
            const { id, name } = entry;
            return (
              <WorkspaceNavigationItem
                key={id}
                icon={pluginIcons.get(id) ?? Puzzle}
                active={selected === id}
                label={name}
                action={enableSwitch(entry)}
                onClick={() => onSelect(id)}
              />
            );
          })}
        </nav>
      )}
    </div>
  );
}

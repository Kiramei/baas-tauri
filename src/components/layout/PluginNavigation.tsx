import { Image, Map, Puzzle } from "lucide-react";
import { useAppTranslation } from "@/shared/useAppTranslation";
import { FormSelect } from "@/components/ui/FormSelect";
import { SearchInput } from "@/components/ui/SearchInput";
import { WorkspaceNavigationItem } from "./WorkspaceNavigationItem";
import { AUTO_PUSH_PLUGIN_ID } from "@/features/autoPushSettings";
import { RESTORE_ARTWORK_PLUGIN_ID } from "@/components/plugins/RestoreArtworkPlugin";

export function PluginNavigation({
  plugins,
  selected,
  query,
  onQueryChange,
  onSelect,
  compact = false,
}: {
  plugins: readonly { id: string; name: string }[];
  selected: string;
  query: string;
  onQueryChange: (query: string) => void;
  onSelect: (id: string) => void;
  compact?: boolean;
}) {
  const { t } = useAppTranslation();
  const catalogLabel = t("plugins.catalog");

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
        <FormSelect
          value={selected}
          onChange={onSelect}
          options={plugins.map(({ id, name }) => ({ value: id, label: name }))}
          ariaLabel={catalogLabel}
        />
      ) : (
        <nav
          className="min-h-0 min-w-0 flex-1 space-y-1 overflow-x-hidden overflow-y-auto overscroll-contain"
          aria-label={catalogLabel}
          data-plugin-list-scroll
        >
          {plugins.map(({ id, name }) => (
            <WorkspaceNavigationItem
              key={id}
              icon={
                id === AUTO_PUSH_PLUGIN_ID ? Map : id === RESTORE_ARTWORK_PLUGIN_ID ? Image : Puzzle
              }
              active={selected === id}
              label={name}
              onClick={() => onSelect(id)}
            />
          ))}
        </nav>
      )}
    </div>
  );
}

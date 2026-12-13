import { useCallback, useId, useMemo, useRef, type ReactNode } from "react";
import { LoaderCircle, Play } from "lucide-react";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/Tabs";
import {
  ConfigurationGroup,
  ConfigurationRow,
  ConfigurationToggle,
} from "@/components/configuration/ConfigurationControls";
import { ConfigurationHistoryControls } from "@/components/configuration/ConfigurationHistoryControls";
import { ExplorePlanEditor } from "@/components/configuration/ExplorePlanEditor";
import { FormInput } from "@/components/ui/FormInput";
import { OrderedMultiSelector } from "@/components/MultiSelector";
import { useAppTranslation } from "@/shared/useAppTranslation";
import { useWebSocketStore } from "@/store/WebsocketStore";
import { useConfigurationDraft } from "@/shared/useConfigurationDraft";
import { useProfileTask } from "@/shared/useProfileTask";
import { useConfigurationWorkspace } from "@/shared/useConfigurationWorkspace";
import { serverMap } from "@/shared/GlobalUtilities";
import { toast } from "sonner";
import type { ProfileProps } from "@/types/app";
import type { ConfigurationHistorySection } from "@/shared/ConfigurationHistory";
import { propertyKey } from "@/shared/I18nKeys";
import type { StageTask } from "./autoPushSettings";
import {
  mainStoryEpisodeOptions,
  hasConfigurationField,
  parseMainStoryRegions,
  readMainStoryRegions,
  serializeStageConfig,
  type StageConfigDraft,
} from "./upstreamConfig";
import "@/components/configuration/configuration-forms.css";

interface StageActionOptions {
  compact?: boolean;
  blocked?: boolean;
}

export function StageActionButton({
  label,
  compact,
  disabled,
  pending,
  onClick,
}: {
  label: string;
  compact?: boolean;
  disabled?: boolean;
  pending?: boolean;
  onClick: () => void;
}) {
  const { t } = useAppTranslation();
  const Icon = pending ? LoaderCircle : Play;
  return (
    <button
      type="button"
      className={compact ? "configuration-action" : "stage-task-action disabled:opacity-40"}
      aria-label={compact ? `${t("common.execute")}: ${label}` : undefined}
      disabled={disabled}
      onClick={onClick}
    >
      {compact && (
        <Icon size={13} className={pending ? "animate-spin" : undefined} aria-hidden="true" />
      )}
      <span>{compact ? t("common.execute") : label}</span>
      {!compact && (
        <Icon size={14} className={pending ? "animate-spin" : undefined} aria-hidden="true" />
      )}
    </button>
  );
}

export function useStageEpisodes(profileId?: string) {
  const episodes = useWebSocketStore((state) => {
    const location = profileId ? state.configStore[profileId]?.server : undefined;
    return location
      ? state.staticStore.main_story_available_episodes?.[serverMap[location]]
      : undefined;
  });
  return useMemo(
    () => (Array.isArray(episodes) ? mainStoryEpisodeOptions(episodes) : undefined),
    [episodes]
  );
}

const NO_EPISODES: readonly number[] = [];

/** Shared by the bundled plugin and backends that still expose only the profile task commands. */
export function StageEditor({
  profileId,
  draft,
  onChange,
  renderAction,
  supportsSimpleMode = true,
  supportsStorySelection = true,
  requireEpisodeCatalog = false,
  disabled,
  children,
}: {
  profileId: string;
  draft: StageConfigDraft;
  onChange: (patch: Partial<StageConfigDraft>) => void;
  renderAction: (task: StageTask, label: string, options?: StageActionOptions) => ReactNode;
  supportsSimpleMode?: boolean;
  supportsStorySelection?: boolean;
  requireEpisodeCatalog?: boolean;
  disabled?: boolean;
  children?: ReactNode;
}) {
  const { t } = useAppTranslation();
  const staticConfig = useWebSocketStore((state) => state.staticStore);
  const location = useWebSocketStore((state) => state.configStore[profileId]?.server);
  const server = location ? serverMap[location] : undefined;
  const episodes = useStageEpisodes(profileId);
  const availableEpisodes = episodes ?? NO_EPISODES;
  const storyErrorId = useId();
  const storySelection = parseMainStoryRegions(
    draft.main_story_regions,
    requireEpisodeCatalog ? availableEpisodes : episodes
  );
  const storyError = !supportsStorySelection
    ? null
    : storySelection.error === "format"
      ? t("stage.mainStoryInvalidEpisodes")
      : storySelection.error === "unavailable"
        ? availableEpisodes.length
          ? t("stage.mainStoryUnavailableEpisodes", { episodes: availableEpisodes.join(", ") })
          : t("stage.mainStoryCatalogPending")
        : null;
  const storyValues = [
    ...new Set(
      draft.main_story_regions
        .split(",")
        .map((value) => value.trim())
        .filter(Boolean)
    ),
  ];
  const event = server ? staticConfig.current_game_activity?.[server] : undefined;
  const eventName = event?.activity_name ?? t("stage.noEvent");
  const eventTable = useMemo(() => {
    const result: [string, string][] = [];
    (["story", "mission", "challenge"] as const).forEach((type) => {
      Object.entries(event?.[type] ?? {}).forEach(([name, property]) =>
        result.push([name, String(property)])
      );
    });
    return result;
  }, [event]);

  return (
    <fieldset disabled={disabled} className="min-w-0">
      <Tabs defaultValue="explore" className="w-full">
        <TabsList className="mb-5 w-full">
          <TabsTrigger value="explore">{t("stage.exploreTab")}</TabsTrigger>
          <TabsTrigger value="event">{t("stage.eventTab")}</TabsTrigger>
        </TabsList>
        <TabsContent value="explore" className="space-y-7">
          <ConfigurationGroup title={t("stage.exploreTab")}>
            <ConfigurationToggle
              label={t("stage.simpleMode")}
              description={
                supportsSimpleMode
                  ? t("configurationHelp.exploreSimpleMode")
                  : t("configurationHelp.backendUpdateRequired")
              }
              disabled={!supportsSimpleMode}
              checked={draft.explore_task_use_simple_mode}
              onChange={(value) => onChange({ explore_task_use_simple_mode: value })}
            />
            <ConfigurationToggle
              label={t("stage.manualBoss")}
              description={t("configurationHelp.manualBoss")}
              checked={draft.manual_boss}
              onChange={(value) => onChange({ manual_boss: value })}
            />
            <div className="stage-plan-section">
              <div className="stage-plan-heading">
                <div className="settings-label">{t("stage.normalTask")}</div>
                {renderAction("start_normal_task", t("stage.normalTask"), { compact: true })}
              </div>
              <ExplorePlanEditor
                ariaLabel={t("stage.normalTask")}
                mode="normal"
                chapterRange={staticConfig.explore_normal_task_region_range}
                maxChapter={server ? staticConfig.max_region?.[server] : undefined}
                value={draft.explore_normal_task_list}
                onChange={(value) => onChange({ explore_normal_task_list: value })}
              />
            </div>
            <div className="stage-plan-section">
              <div className="stage-plan-heading">
                <div className="settings-label">{t("stage.hardTask")}</div>
                {renderAction("start_hard_task", t("stage.hardTask"), { compact: true })}
              </div>
              <ExplorePlanEditor
                ariaLabel={t("stage.hardTask")}
                mode="hard"
                chapterRange={staticConfig.explore_hard_task_region_range}
                maxChapter={server ? staticConfig.max_region?.[server] : undefined}
                value={draft.explore_hard_task_list}
                onChange={(value) => onChange({ explore_hard_task_list: value })}
              />
            </div>
          </ConfigurationGroup>
          <ConfigurationGroup title={t("stage.story")}>
            <ConfigurationRow
              label={t("stage.mainStoryEpisodes")}
              description={
                supportsStorySelection
                  ? t("configurationHelp.mainStoryEpisodes")
                  : t("configurationHelp.backendUpdateRequired")
              }
              className="configuration-row-stacked"
            >
              <fieldset disabled={!supportsStorySelection} className="min-w-0 space-y-3">
                <OrderedMultiSelector
                  values={storyValues}
                  alternatives={availableEpisodes.map(String)}
                  onChange={(values: string[]) =>
                    supportsStorySelection && onChange({ main_story_regions: values.join(",") })
                  }
                />
                <FormInput
                  aria-label={t("stage.mainStoryEpisodeList")}
                  aria-invalid={Boolean(storyError)}
                  aria-describedby={storyError ? storyErrorId : undefined}
                  value={draft.main_story_regions}
                  onChange={(event) => onChange({ main_story_regions: event.target.value })}
                  placeholder={t("stage.mainStoryAllEpisodes")}
                  spellCheck={false}
                />
                {storyError ? (
                  <p id={storyErrorId} role="alert" className="text-xs text-destructive">
                    {storyError}
                  </p>
                ) : !storySelection.value ? (
                  <p className="text-xs text-muted-foreground">{t("stage.mainStoryAllEpisodes")}</p>
                ) : null}
              </fieldset>
            </ConfigurationRow>
            <div className="stage-task-actions stage-story-actions">
              {renderAction("start_main_story", t("stage.story.main"), {
                blocked: Boolean(storyError),
              })}
              {renderAction("start_group_story", t("stage.story.group"))}
              {renderAction("start_mini_story", t("stage.story.mini"))}
              {renderAction("start_event_recap_story", t("stage.story.eventRecap"))}
            </div>
          </ConfigurationGroup>
          {children}
        </TabsContent>
        <TabsContent value="event" className="space-y-7">
          <ConfigurationGroup title={t("stage.eventTab")}>
            <ConfigurationRow label={t("stage.currentEvent")} className="stage-event-name">
              <span className="text-sm">{eventName}</span>
            </ConfigurationRow>
            <div className="stage-task-actions">
              {renderAction("start_explore_activity_story", t("stage.story"))}
              {renderAction("start_explore_activity_mission", t("stage.mission"))}
              {renderAction("start_explore_activity_challenge", t("stage.challenge"))}
            </div>
          </ConfigurationGroup>
          {eventTable.length > 0 && (
            <ConfigurationGroup title={t("stage.attrTable")}>
              <dl className="stage-attribute-grid">
                {eventTable.map(([stage, attribute], index) => (
                  <div key={stage + index}>
                    <dt>{stage}</dt>
                    <dd>{t(propertyKey(attribute))}</dd>
                  </div>
                ))}
              </dl>
            </ConfigurationGroup>
          )}
        </TabsContent>
      </Tabs>
    </fieldset>
  );
}

export default function StageConfig({
  profileId,
  setActivePage,
}: { profileId: string } & Pick<ProfileProps, "setActivePage">) {
  const { t } = useAppTranslation();
  const settings = useWebSocketStore((state) => state.configStore[profileId]);
  const availableEpisodes = useStageEpisodes(profileId) ?? NO_EPISODES;
  const initial = useMemo<StageConfigDraft>(
    () => ({
      manual_boss: settings?.manual_boss ?? false,
      explore_task_use_simple_mode: settings?.explore_task_use_simple_mode ?? false,
      explore_normal_task_list: settings?.explore_normal_task_list ?? "",
      explore_hard_task_list: settings?.explore_hard_task_list ?? "",
      main_story_regions: readMainStoryRegions(settings?.main_story_regions),
    }),
    [settings]
  );
  const [draft, setDraft, flush] = useConfigurationDraft(profileId, "stage", initial, {
    serialize: (value) => serializeStageConfig(value, availableEpisodes, settings),
  });
  const { pendingTask, runTask } = useProfileTask<StageTask>(profileId, setActivePage);
  const { select } = useConfigurationWorkspace(profileId);
  const rootRef = useRef<HTMLDivElement>(null);
  const openHistorySection = useCallback(
    (section: ConfigurationHistorySection) => {
      if (section === "stage") return;
      select(section);
      setActivePage?.("configuration");
    },
    [select, setActivePage]
  );

  return (
    <div ref={rootRef} aria-busy={pendingTask !== null}>
      <div className="mb-3 flex items-center justify-end gap-2">
        {pendingTask !== null && (
          <p role="status" className="mr-auto text-sm text-muted-foreground">
            {t("stage.executionPreparing")}
          </p>
        )}
        <ConfigurationHistoryControls
          profileId={profileId}
          rootRef={rootRef}
          onApplied={openHistorySection}
        />
      </div>
      <StageEditor
        profileId={profileId}
        draft={draft}
        onChange={(patch) => setDraft((previous) => ({ ...previous, ...patch }))}
        supportsSimpleMode={hasConfigurationField(settings, "explore_task_use_simple_mode")}
        supportsStorySelection={hasConfigurationField(settings, "main_story_regions")}
        requireEpisodeCatalog
        disabled={!settings || pendingTask !== null}
        renderAction={(task, label, options) => (
          <StageActionButton
            label={label}
            compact={options?.compact}
            disabled={options?.blocked}
            pending={pendingTask === task}
            onClick={() => {
              if (task === "start_hard_task" && !String(draft.explore_hard_task_list).trim()) {
                toast.error(t("stage.noHardTask"));
                return;
              }
              if (task === "start_normal_task" && !String(draft.explore_normal_task_list).trim()) {
                toast.error(t("stage.noNormalTask"));
                return;
              }
              void runTask(task, serializeStageConfig(draft, availableEpisodes, settings), flush);
            }}
          />
        )}
      />
    </div>
  );
}

import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import { useTranslation } from "react-i18next";
import { createPortal } from "react-dom";
import { AlertCircle, Loader2, Play, RefreshCw, Trash2, Upload } from "lucide-react";
import { Button } from "@/components/ui/Button";
import { SettingsGroup, SettingsRow } from "@/components/settings/SettingsControls";
import {
  ConfigurationSelect,
  ConfigurationToggle,
} from "@/components/configuration/ConfigurationControls";
import { PluginNavigation } from "@/components/layout/PluginNavigation";
import { useWindowLayout } from "@/context/WindowLayoutProvider";
import { useSetUISettings, useUISetting } from "@/context/UISettingsProvider";
import { LEGACY_APPEARANCE_ID, patchLegacyAppearance } from "@/shared/LegacyAppearance";
import { isLegacyPackFile, useLegacyPack } from "@/shared/useLegacyAppearance";
import LegacyAppearancePlugin from "@/components/plugins/LegacyAppearancePlugin";
import AutoPushEditor, { isInlineAutoPushAction } from "@/components/plugins/AutoPushEditor";
import PowerPlansPanel from "@/components/plugins/PowerPlansPanel";
import { scheduledSettingsCustomFields } from "@/components/plugins/ScheduledSettingsFields";
import RestoreArtworkPlugin, {
  RESTORE_ARTWORK_PLUGIN_ID,
} from "@/components/plugins/RestoreArtworkPlugin";
import StageConfig, { useStageEpisodes } from "@/features/StageConfig";
import {
  AUTO_PUSH_PLUGIN_ID,
  autoPushStageField,
  hasAutoPushEditor,
  importProfileStageSettings,
  patchAutoPushDraft,
  readAutoPushDraft,
} from "@/features/autoPushSettings";
import { parseMainStoryRegions } from "@/features/upstreamConfig";
import type { ProfileProps } from "@/types/app";
import { Modal } from "@/components/ui/Modal";
import PluginResultView from "@/components/plugins/PluginResultView";
import BuiltinToolForm from "@/components/plugins/BuiltinToolForm";
import { InventoryToolResult } from "@/components/plugins/InventoryTool";
import HoardToolResult from "@/components/plugins/HoardToolResult";
import EquipmentToolResult from "@/components/plugins/EquipmentToolResult";
import { PluginSettingsAutosave } from "@/shared/PluginSettingsAutosave";
import { beforeLightweightMode } from "@/shared/LightweightMode";
import { isBuiltinTool, isDeviceAction, jsonRecord } from "@/shared/PluginTools";
import {
  hoardActionInput,
  hoardPlanInputSchema,
  nextHoardMailSnapshot,
  type HoardMailSnapshot,
} from "@/shared/HoardMailbox";
import { useApp } from "@/context/AppContext";
import { useWebSocketStore } from "@/store/WebsocketStore";
import {
  pluginDefaults,
  pluginJsonEqual,
  pluginCommandConnection,
  pluginRequest,
  PluginRequestError,
  pluginText,
  validatePluginValue,
  createPluginRequestId,
  consumeRequestedPlugin,
  PLUGIN_OPEN_EVENT,
  type JsonValue,
  type PluginAction,
  type PluginCatalog,
  type PluginDescriptor,
  type PluginJob,
  type PluginSettings,
  type PluginSchema,
  type PluginValidationIssue,
} from "@/shared/Plugins";
import "./configuration-page.css";
import "./plugins-page.css";

type PluginRequester = typeof pluginRequest;
type PluginConfirmation = { pluginId: string; kind: "trust" | "uninstall" };
const isJobActive = (job: PluginJob | null) => job?.state === "queued" || job?.state === "running";

function ErrorNotice({ error }: { error: unknown }) {
  const { t } = useTranslation();
  const code = error instanceof PluginRequestError ? error.code : "request_failed";
  const errorMessages: Record<string, string> = {
    unsupported: t("plugins.errors.unsupported"),
    connection_unavailable: t("plugins.errors.connectionUnavailable"),
    session_changed: t("plugins.errors.sessionChanged"),
    timeout: t("plugins.errors.timeout"),
  };
  const known = code in errorMessages;
  return (
    <div
      role="alert"
      className="flex min-w-0 items-start gap-2 rounded-lg border border-destructive/30 bg-destructive/5 p-3 text-sm"
    >
      <AlertCircle className="mt-0.5 size-4 shrink-0 text-destructive" />
      <div className="min-w-0 break-words">
        {known ? errorMessages[code] : t("plugins.errors.requestFailed")}
        {!known && error instanceof Error && (
          <p className="mt-1 whitespace-pre-wrap text-xs text-muted-foreground">{error.message}</p>
        )}
      </div>
    </div>
  );
}

function ValidationNotice({
  issues,
  invalid,
}: {
  issues: PluginValidationIssue[];
  invalid: boolean;
}) {
  const { t } = useTranslation();
  const messages = {
    required: t("plugins.validation.required"),
    type: t("plugins.validation.type"),
    enum: t("plugins.validation.enum"),
    unknown: t("plugins.validation.unknown"),
  };
  const limitMessage = (reason: string, count: number) => {
    switch (reason) {
      case "minimum":
        return t("plugins.validation.minimum", { count });
      case "maximum":
        return t("plugins.validation.maximum", { count });
      case "minLength":
        return t("plugins.validation.minLength", { count });
      case "maxLength":
        return t("plugins.validation.maxLength", { count });
      case "minItems":
        return t("plugins.validation.minItems", { count });
      default:
        return t("plugins.validation.maxItems", { count });
    }
  };
  if (!issues.length && !invalid) return null;
  return (
    <ul className="space-y-1 text-xs text-destructive" aria-live="polite">
      {invalid && <li>{t("plugins.invalidValue")}</li>}
      {issues.slice(0, 8).map((issue, index) => (
        <li key={index} className="break-words">
          {issue.path}:{" "}
          {issue.reason in messages
            ? messages[issue.reason as keyof typeof messages]
            : limitMessage(issue.reason, issue.limit ?? 0)}
        </li>
      ))}
    </ul>
  );
}

function ActionPanel({
  action,
  plugin,
  blocked,
  pending,
  onRun,
  mailboxSnapshot,
  initialInput,
}: {
  action: PluginAction;
  plugin: PluginDescriptor;
  blocked: boolean;
  pending: boolean;
  onRun: (input: JsonValue) => void;
  mailboxSnapshot: HoardMailSnapshot | null;
  initialInput?: JsonValue;
}) {
  const { t, i18n } = useTranslation();
  const isHoardPlan = isBuiltinTool(plugin, "baas.hoard-ap") && action.id === "plan";
  const inputSchema = isHoardPlan ? hoardPlanInputSchema(action.input_schema) : action.input_schema;
  const hasInput =
    inputSchema.type !== "object" || Object.keys(inputSchema.properties ?? {}).length > 0;
  const [editedValues, setValues] = useState<JsonValue>();
  const values =
    editedValues === undefined ? (initialInput ?? pluginDefaults(inputSchema)) : editedValues;
  const [useSnapshot, setUseSnapshot] = useState(false);
  const [invalidPaths, setInvalidPaths] = useState<Record<string, boolean>>({});
  const onInvalid = useCallback(
    (path: string, invalid: boolean) => setInvalidPaths((prev) => ({ ...prev, [path]: invalid })),
    []
  );
  const invalid = Object.values(invalidPaths).some(Boolean);
  const input = isBuiltinTool(plugin, "baas.hoard-ap")
    ? hoardActionInput(action.id, values, mailboxSnapshot, useSnapshot)
    : values;
  const issues = validatePluginValue(action.input_schema, input);
  const canRun = !blocked && !pending;
  return (
    <>
      {action.description && (
        <p className="settings-block settings-description">
          {pluginText(action.description, i18n.language)}
        </p>
      )}
      {hasInput && (
        <BuiltinToolForm
          plugin={plugin}
          actionId={action.id}
          schema={inputSchema}
          value={values}
          onChange={setValues}
          onInvalid={onInvalid}
          disabled={!canRun}
        />
      )}
      {isHoardPlan && (
        <ConfigurationToggle
          label={t("plugins.hoardMail.useLatest")}
          description={[
            mailboxSnapshot
              ? t("plugins.hoardMail.selectedSnapshot", {
                  count: mailboxSnapshot.parcels.length,
                  amount: mailboxSnapshot.total_ap,
                })
              : t("plugins.hoardMail.scanFirst"),
            t("plugins.hoardMail.revalidate"),
          ].join(" ")}
          checked={useSnapshot && mailboxSnapshot !== null}
          disabled={!canRun || mailboxSnapshot === null}
          onChange={setUseSnapshot}
        />
      )}
      <div className="settings-block space-y-2">
        <ValidationNotice issues={issues} invalid={invalid} />
        <div className="flex flex-wrap items-center gap-3">
          <Button
            size="sm"
            className="text-xs"
            onClick={() => onRun(input)}
            disabled={!canRun || invalid || issues.length > 0}
          >
            {pending ? <Loader2 className="animate-spin" /> : <Play />}
            {t("plugins.run")}
          </Button>
          <span className="text-xs text-muted-foreground">
            {isDeviceAction(action) ? t("plugins.deviceTask") : t("plugins.compute")}
          </span>
        </div>
      </div>
    </>
  );
}

function JobPanel({
  job,
  configId,
  request,
  onChange,
  schema,
  plugin,
  children,
}: {
  job: PluginJob;
  schema?: PluginSchema;
  plugin: PluginDescriptor;
  children?: ReactNode;
  configId: string;
  request: PluginRequester;
  onChange: (job: PluginJob) => void;
}) {
  const { t, i18n } = useTranslation();
  const [error, setError] = useState<unknown>(null);
  const [cancelling, setCancelling] = useState(false);
  const [retry, setRetry] = useState(0);
  useEffect(() => {
    if (!isJobActive(job)) return;
    let disposed = false;
    let timer: ReturnType<typeof setTimeout>;
    const poll = async () => {
      try {
        const next = await request<PluginJob>("get_plugin_job", configId, { job_id: job.id });
        if (disposed) return;
        setError(null);
        onChange(next);
        if (isJobActive(next)) timer = setTimeout(() => void poll(), 1000);
      } catch (failure) {
        if (!disposed) setError(failure);
      }
    };
    timer = setTimeout(() => void poll(), 500);
    return () => {
      disposed = true;
      clearTimeout(timer);
    };
  }, [job.id, job.state, configId, request, onChange, retry]);
  const cancel = async () => {
    setCancelling(true);
    try {
      onChange(await request<PluginJob>("cancel_plugin_job", configId, { job_id: job.id }));
    } catch (failure) {
      setError(failure);
    } finally {
      setCancelling(false);
    }
  };
  const stateLabels = {
    queued: t("plugins.job.queued"),
    running: t("plugins.job.running"),
    succeeded: t("plugins.job.succeeded"),
    failed: t("plugins.job.failed"),
    cancelled: t("plugins.job.cancelled"),
  };
  const actionName = pluginText(
    plugin.actions.find(({ id }) => id === job.action_id)?.name,
    i18n.language
  );
  return (
    <div aria-live="polite" data-plugin-job={job.state}>
      <SettingsGroup title={stateLabels[job.state]}>
        <SettingsRow label={actionName || job.action_id}>
          {isJobActive(job) && (
            <Button
              size="sm"
              className="text-xs"
              variant="outline"
              disabled={cancelling}
              onClick={() => void cancel()}
            >
              <Loader2 className={cancelling ? "animate-spin" : "hidden"} />
              {t("common.cancel")}
            </Button>
          )}
        </SettingsRow>
        {(job.result !== undefined || job.error || Boolean(error)) && (
          <div className="settings-block space-y-3">
            {job.result !== undefined &&
              (isBuiltinTool(plugin, "baas.hoard-ap") ? (
                <HoardToolResult value={job.result} />
              ) : isBuiltinTool(plugin, "baas.equipment-planner") ? (
                <EquipmentToolResult value={job.result} schema={schema} />
              ) : isBuiltinTool(plugin, "baas.inventory-calculator") ? (
                <>
                  <InventoryToolResult value={job.result} />
                  <details className="min-w-0">
                    <summary className="cursor-pointer text-xs text-muted-foreground">
                      {t("plugins.rawResult")}
                    </summary>
                    <PluginResultView value={job.result} schema={schema} />
                  </details>
                </>
              ) : (
                <PluginResultView value={job.result} schema={schema} />
              ))}
            {job.error && (
              <p className="whitespace-pre-wrap break-words text-sm text-destructive">
                {job.error.message}
              </p>
            )}
            {error ? (
              <>
                <ErrorNotice error={error} />
                <Button
                  variant="outline"
                  size="sm"
                  className="text-xs"
                  onClick={() => {
                    setError(null);
                    setRetry((value) => value + 1);
                  }}
                >
                  {t("plugins.refresh")}
                </Button>
              </>
            ) : null}
          </div>
        )}
        {children}
      </SettingsGroup>
    </div>
  );
}

function PluginDetail({
  plugin,
  configId,
  profileName,
  setActivePage,
  request,
  autosave,
  busy,
  beginOperation,
  onUninstall,
  job,
  onJob,
  mailboxSnapshot,
}: {
  plugin: PluginDescriptor;
  configId?: string;
  profileName?: string;
  setActivePage?: ProfileProps["setActivePage"];
  request: PluginRequester;
  autosave: PluginSettingsAutosave;
  busy: boolean;
  beginOperation: (pluginId: string) => (() => void) | null;
  onUninstall?: () => void;
  job: PluginJob | null;
  onJob: (job: PluginJob) => void;
  mailboxSnapshot: HoardMailSnapshot | null;
}) {
  const { t, i18n } = useTranslation();
  const autoPush = isBuiltinTool(plugin, AUTO_PUSH_PLUGIN_ID);
  const autoSaveStatus = useSyncExternalStore(autosave.subscribe, autosave.getSnapshot);
  const editorActive = useRef(false);
  useEffect(() => {
    editorActive.current = true;
    return () => {
      editorActive.current = false;
      if (autoPush) void autosave.flush();
    };
  }, [autosave, autoPush]);
  const structuredPush = hasAutoPushEditor(plugin);
  const episodes = useStageEpisodes(structuredPush ? configId : undefined);
  const profileConfig = useWebSocketStore((state) =>
    configId ? state.configStore[configId] : undefined
  );
  const [settings, setSettings] = useState<PluginSettings | null>(null);
  const [formGeneration, setFormGeneration] = useState(0);
  const [draft, setDraft] = useState<JsonValue>(() => pluginDefaults(plugin.settings_schema));
  const [invalidPaths, setInvalidPaths] = useState<Record<string, boolean>>({});
  const [error, setError] = useState<unknown>(null);
  const [loading, setLoading] = useState(Boolean(configId));
  const [pendingAction, setPendingAction] = useState<string | null>(null);
  const actionRequest = useRef<{ key: string; id: string } | null>(null);
  const [saved, setSaved] = useState(false);
  const [reload, setReload] = useState(0);
  const [selectedActionId, setSelectedActionId] = useState(plugin.actions[0]?.id ?? "");
  useEffect(() => {
    if (!configId || plugin.state !== "available") {
      setLoading(false);
      return;
    }
    let disposed = false;
    setLoading(true);
    setError(null);
    const readSettings = async () => {
      if (autoPush) await autosave.flush();
      if (!disposed)
        return request<PluginSettings>("get_plugin_settings", configId, { plugin_id: plugin.id });
    };
    void readSettings()
      .then((value) => {
        if (!disposed && value) {
          if (autoPush) autosave.load(value);
          setSettings(value);
          setFormGeneration((generation) => generation + 1);
          const configured = useWebSocketStore.getState().configStore[configId];
          setDraft(
            structuredPush && value.revision === 0
              ? importProfileStageSettings(value.values, configured)
              : value.values
          );
          setInvalidPaths({});
          setSaved(false);
        }
      })
      .catch((failure) => {
        if (!disposed) setError(failure);
      })
      .finally(() => {
        if (!disposed) setLoading(false);
      });
    return () => {
      disposed = true;
    };
  }, [autosave, autoPush, configId, plugin.id, plugin.state, request, reload, structuredPush]);
  const onInvalid = useCallback(
    (path: string, invalid: boolean) => {
      setInvalidPaths((prev) => ({ ...prev, [path]: invalid }));
      if (autoPush && invalid) autosave.schedule(null);
    },
    [autosave, autoPush]
  );
  const storySelection = structuredPush
    ? parseMainStoryRegions(readAutoPushDraft(draft).main_story_regions, episodes)
    : null;
  const invalid = Boolean(storySelection?.error) || Object.values(invalidPaths).some(Boolean);
  const hasSettings = Object.keys(plugin.settings_schema.properties ?? {}).length > 0;
  const settingsIssues = validatePluginValue(plugin.settings_schema, draft);
  const settingsDirty =
    hasSettings && settings !== null && !pluginJsonEqual(draft, settings.values);
  const extraActions = structuredPush
    ? plugin.actions.filter((action) => !isInlineAutoPushAction(action))
    : plugin.actions;
  const selectedAction =
    extraActions.find((action) => action.id === selectedActionId) ?? extraActions[0];
  const stageField = autoPush && selectedAction ? autoPushStageField(selectedAction) : undefined;
  const savedStage = stageField ? settings?.values[stageField] : undefined;
  // Keep execution-only controls out of the generic settings form on newer backends.
  const executionFields = new Set<string | undefined>(
    autoPush && !structuredPush ? plugin.actions.map(autoPushStageField) : []
  );
  const visibleSettingsSchema = executionFields.size
    ? {
        ...plugin.settings_schema,
        properties: Object.fromEntries(
          Object.entries(plugin.settings_schema.properties ?? {}).filter(
            ([field]) => !executionFields.has(field)
          )
        ),
      }
    : plugin.settings_schema;
  const actionsBlocked =
    !configId ||
    !plugin.enabled ||
    plugin.state !== "available" ||
    busy ||
    loading ||
    invalid ||
    (!autoPush && settingsDirty) ||
    (autoPush && settingsIssues.length > 0) ||
    (hasSettings && !settings);
  // Older hosts report a generic device failure on Quest. Only the player can
  // confirm that starting a separate event run is appropriate.
  const eventMission =
    structuredPush &&
    job?.state === "failed" &&
    job.action_id === "current_stage" &&
    job.error?.code === "DEVICE_TASK_FAILED" &&
    plugin.actions.find(
      (action) =>
        action.id === "activity_mission" &&
        isInlineAutoPushAction(action) &&
        validatePluginValue(action.input_schema, {}).length === 0
    );
  const runAction = async (action: PluginAction, input: JsonValue) => {
    if (actionsBlocked) return;
    const finish = beginOperation(plugin.id);
    if (!finish) return;
    setPendingAction(action.id);
    setError(null);
    const key = JSON.stringify([action.id, input]);
    if (actionRequest.current?.key !== key)
      actionRequest.current = { key, id: createPluginRequestId() };
    try {
      if (autoPush && hasSettings) {
        const values = storySelection
          ? patchAutoPushDraft(draft, { main_story_regions: storySelection.value })
          : jsonRecord(draft);
        if (!(await autosave.flush(values)) || !editorActive.current) return;
      }
      const nextJob = await request<PluginJob>("run_plugin_action", configId, {
        plugin_id: plugin.id,
        action_id: action.id,
        input,
        request_id: actionRequest.current.id,
      });
      actionRequest.current = null;
      onJob(nextJob);
    } catch (failure) {
      setError(failure);
    } finally {
      finish();
      setPendingAction(null);
    }
  };
  const save = async () => {
    if (!settings || !configId || invalid || settingsIssues.length || busy) return;
    const finish = beginOperation(plugin.id);
    if (!finish) return;
    setSaved(false);
    setError(null);
    try {
      const next = await request<PluginSettings>("update_plugin_settings", configId, {
        plugin_id: plugin.id,
        revision: settings.revision,
        values: draft,
      });
      setSettings(next);
      setDraft(next.values);
      setInvalidPaths({});
      setSaved(true);
    } catch (failure) {
      setError(failure);
    } finally {
      finish();
    }
  };
  const changeDraft = (value: JsonValue) => {
    setDraft(value);
    setSaved(false);
    if (!autoPush) return;
    const story = structuredPush
      ? parseMainStoryRegions(readAutoPushDraft(value).main_story_regions, episodes)
      : null;
    autosave.schedule(
      story?.error || validatePluginValue(plugin.settings_schema, value).length
        ? null
        : story
          ? patchAutoPushDraft(value, { main_story_regions: story.value })
          : jsonRecord(value)
    );
  };
  const importedStage = structuredPush ? importProfileStageSettings(draft, profileConfig) : draft;
  const useProfileStage = structuredPush && !pluginJsonEqual(draft, importedStage);
  const name = pluginText(plugin.name, i18n.language);
  const description = pluginText(plugin.description, i18n.language);
  const permissions = plugin.permissions.map((permission) =>
    permission === "compute"
      ? t("plugins.permissionCompute")
      : permission === "device.tasks"
        ? t("plugins.permissionDevice")
        : permission
  );
  const savingAutomatically = autoPush && autoSaveStatus.state === "saving";
  const showSaveStatus =
    saved || savingAutomatically || (autoPush && autoSaveStatus.state === "saved");
  const revisionConflict =
    autoPush &&
    autoSaveStatus.state === "error" &&
    autoSaveStatus.error instanceof PluginRequestError &&
    autoSaveStatus.error.code.toLowerCase() === "revision_conflict";
  const settingsActions = (!autoPush || useProfileStage || showSaveStatus) && (
    <div className="flex flex-wrap items-center gap-2" data-plugin-settings-actions>
      {!autoPush && (
        <>
          <Button
            size="sm"
            className="text-xs"
            disabled={busy || invalid || settingsIssues.length > 0 || !settingsDirty}
            onClick={() => void save()}
          >
            {t("plugins.saveSettings")}
          </Button>
          <Button
            variant="outline"
            size="sm"
            className="text-xs"
            disabled={busy}
            onClick={() => setReload((value) => value + 1)}
          >
            <RefreshCw />
            {t("plugins.reloadSettings")}
          </Button>
        </>
      )}
      {useProfileStage && (
        <Button
          variant="ghost"
          size="sm"
          className="text-xs"
          disabled={busy}
          onClick={() => changeDraft(importedStage)}
        >
          {t("plugins.autoPush.importProfile")}
        </Button>
      )}
      {showSaveStatus && (
        <span role="status" className="text-xs text-muted-foreground">
          {savingAutomatically ? t("plugins.saving") : t("plugins.saved")}
        </span>
      )}
    </div>
  );
  return (
    <article
      className="configuration-editor plugin-detail space-y-7"
      data-plugin-detail={plugin.id}
    >
      <header className="space-y-2">
        <div className="flex min-w-0 flex-wrap items-baseline gap-x-3 gap-y-1">
          <h2 className="min-w-0 wrap-anywhere text-2xl font-semibold tracking-tight">{name}</h2>
          {profileName && (
            <span className="min-w-0 wrap-anywhere text-sm text-muted-foreground">
              {profileName}
            </span>
          )}
        </div>
        {description && (
          <p className="wrap-anywhere text-sm text-muted-foreground">{description}</p>
        )}
      </header>
      {!configId && <p className="text-sm text-muted-foreground">{t("plugins.chooseProfile")}</p>}
      {plugin.state !== "available" && (
        <p role="alert" className="wrap-anywhere text-sm text-destructive">
          {plugin.state === "incompatible" ? t("plugins.incompatible") : t("plugins.pluginError")}
          {plugin.error ? `: ${plugin.error.message}` : ""}
        </p>
      )}
      {error ? <ErrorNotice error={error} /> : null}
      {autoPush && autoSaveStatus.state === "error" && (
        <div className="space-y-2">
          <ErrorNotice error={autoSaveStatus.error} />
          {revisionConflict && (
            <Button size="sm" variant="outline" onClick={() => setReload((value) => value + 1)}>
              {t("plugins.autoPush.useServerSettings")}
            </Button>
          )}
        </div>
      )}
      {plugin.actions.length > 0 &&
        plugin.state === "available" &&
        configId &&
        (!plugin.enabled || (!autoPush && settingsDirty)) && (
          <p role="status" className="text-sm text-muted-foreground">
            {!plugin.enabled ? t("plugins.enableToRun") : t("pluginTools.saveBeforeRun")}
          </p>
        )}
      {configId && autoPush && plugin.state !== "available" && (
        <StageConfig profileId={configId} setActivePage={setActivePage} />
      )}
      {configId &&
        hasSettings &&
        plugin.state === "available" &&
        (loading ? (
          <p role="status" className="flex items-center gap-2 text-sm text-muted-foreground">
            <Loader2 className="size-4 animate-spin" />
            {t("plugins.loading")}
          </p>
        ) : settings ? (
          <div className="space-y-3">
            {autoPush && settingsActions}
            {structuredPush ? (
              <AutoPushEditor
                key={formGeneration}
                profileId={configId}
                plugin={plugin}
                value={draft}
                setActivePage={setActivePage}
                disabled={busy}
                blocked={actionsBlocked}
                pending={pendingAction}
                onRun={runAction}
                onChange={changeDraft}
                onInvalid={onInvalid}
              />
            ) : (
              <SettingsGroup title={t("plugins.settings")}>
                <BuiltinToolForm
                  key={formGeneration}
                  plugin={plugin}
                  schema={visibleSettingsSchema}
                  value={draft}
                  onChange={changeDraft}
                  onInvalid={onInvalid}
                  customFields={
                    plugin.id === "baas.scheduled-settings"
                      ? scheduledSettingsCustomFields
                      : undefined
                  }
                  disabled={busy}
                />
              </SettingsGroup>
            )}
            <ValidationNotice issues={settingsIssues} invalid={invalid} />
            {!autoPush && settingsActions}
          </div>
        ) : (
          <Button size="sm" variant="outline" onClick={() => setReload((value) => value + 1)}>
            {autoPush ? t("plugins.refresh") : t("plugins.reloadSettings")}
          </Button>
        ))}
      {configId && plugin.id === "baas.scheduled-settings" && plugin.state === "available" && (
        <PowerPlansPanel configId={configId} request={request} disabled={busy} settingsRevision={settings?.revision ?? 0} />
      )}
      {selectedAction && plugin.state === "available" && (
        <SettingsGroup title={t("plugins.actions")}>
          {extraActions.length > 1 ? (
            <ConfigurationSelect
              label={t("pluginTools.chooseAction")}
              className="configuration-row-responsive"
              value={selectedAction.id}
              options={extraActions.map((action) => ({
                value: action.id,
                label: pluginText(action.name, i18n.language),
              }))}
              disabled={busy}
              onChange={setSelectedActionId}
            />
          ) : (
            <SettingsRow label={pluginText(selectedAction.name, i18n.language)}>{null}</SettingsRow>
          )}
          <ActionPanel
            key={selectedAction.id}
            action={selectedAction}
            plugin={plugin}
            mailboxSnapshot={mailboxSnapshot}
            initialInput={
              stageField && savedStage !== undefined ? { [stageField]: savedStage } : undefined
            }
            blocked={actionsBlocked}
            pending={pendingAction === selectedAction.id}
            onRun={(input) => void runAction(selectedAction, input)}
          />
        </SettingsGroup>
      )}
      {job && configId && (
        <JobPanel
          job={job}
          plugin={plugin}
          configId={configId}
          request={request}
          onChange={onJob}
          schema={plugin.actions.find((action) => action.id === job.action_id)?.output_schema}
        >
          {eventMission && (
            <SettingsRow
              label={t("stage.eventTab")}
              description={t("plugins.autoPush.eventMissionFallback")}
              className="configuration-row-responsive"
            >
              <Button
                variant="outline"
                size="sm"
                disabled={actionsBlocked}
                onClick={() => void runAction(eventMission, {})}
              >
                {pluginText(eventMission.name, i18n.language)}
              </Button>
            </SettingsRow>
          )}
        </JobPanel>
      )}
      <SettingsGroup title={t("plugins.details")}>
        <SettingsRow
          label={plugin.source === "builtin" ? t("plugins.builtin") : t("plugins.external")}
          description={plugin.id}
        >
          <span className="wrap-anywhere font-mono text-xs text-muted-foreground">
            {plugin.version}
          </span>
        </SettingsRow>
        {permissions.length > 0 && (
          <SettingsRow
            label={t("plugins.permissions")}
            description={plugin.source === "external" ? t("plugins.permissionsHint") : undefined}
          >
            <span className="block wrap-anywhere text-right text-xs text-muted-foreground">
              {permissions.join(" · ")}
            </span>
          </SettingsRow>
        )}
        {plugin.source === "external" && onUninstall && (
          <SettingsRow label={t("plugins.uninstall")}>
            <Button
              variant="ghost"
              size="sm"
              className="text-xs text-destructive"
              disabled={busy}
              onClick={onUninstall}
            >
              <Trash2 />
              {t("plugins.uninstall")}
            </Button>
          </SettingsRow>
        )}
      </SettingsGroup>
    </article>
  );
}

/** A global catalog with profile-scoped details; exported for native and browser integration checks. */
function PluginsWorkspaceContent({
  configId,
  profileName,
  sidebarTarget,
  hideDesktopPicker,
  setActivePage,
  request = pluginRequest,
}: {
  configId?: string;
  profileName?: string;
  sidebarTarget?: HTMLElement | null;
  hideDesktopPicker?: boolean;
  setActivePage?: ProfileProps["setActivePage"];
  request?: PluginRequester;
}) {
  const { t, i18n } = useTranslation();
  const legacyEnabled = useUISetting((state) => state.legacyAppearance?.enabled ?? false);
  const { assets, busy: legacyBusy } = useLegacyPack();
  const setUiSettings = useSetUISettings();
  const autosave = useMemo(
    () =>
      new PluginSettingsAutosave((revision, values) =>
        request<PluginSettings>("update_plugin_settings", configId, {
          plugin_id: AUTO_PUSH_PLUGIN_ID,
          revision,
          values,
        })
      ),
    [configId, request]
  );
  useEffect(() => {
    const flush = () => void autosave.flush();
    const unsubscribe = beforeLightweightMode(() => autosave.flush());
    const flushWhenHidden = () => {
      if (document.visibilityState === "hidden") flush();
    };
    window.addEventListener("pagehide", flush);
    document.addEventListener("visibilitychange", flushWhenHidden);
    return () => {
      window.removeEventListener("pagehide", flush);
      unsubscribe();
      document.removeEventListener("visibilitychange", flushWhenHidden);
      flush();
    };
  }, [autosave]);
  const [catalog, setCatalog] = useState<PluginCatalog | null>(null);
  const [jobs, setJobs] = useState<Record<string, PluginJob>>({});
  const pendingOperations = useRef(new Set<string>());
  const [busyPlugins, setBusyPlugins] = useState<ReadonlySet<string>>(() => new Set());
  const beginOperation = useCallback((pluginId: string) => {
    const pending = pendingOperations.current;
    if (pending.has(pluginId)) return null;
    pending.add(pluginId);
    setBusyPlugins(new Set(pending));
    return () => {
      pending.delete(pluginId);
      setBusyPlugins(new Set(pending));
    };
  }, []);
  const [mailboxSnapshot, setMailboxSnapshot] = useState<HoardMailSnapshot | null>(null);
  const onJob = useCallback((job: PluginJob) => {
    setJobs((previous) => ({ ...previous, [job.plugin_id]: job }));
    setMailboxSnapshot((previous) => nextHoardMailSnapshot(previous, job));
  }, []);
  const [error, setError] = useState<unknown>(null);
  const [mutationError, setMutationError] = useState<unknown>(null);
  const [confirmation, setConfirmation] = useState<PluginConfirmation | null>(null);
  const [loading, setLoading] = useState(true);
  const [query, setQuery] = useState("");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  useEffect(() => {
    const openRequested = () => {
      const id = consumeRequestedPlugin();
      if (id) {
        setQuery("");
        setSelectedId(id);
      }
    };
    openRequested();
    window.addEventListener(PLUGIN_OPEN_EVENT, openRequested);
    return () => window.removeEventListener(PLUGIN_OPEN_EVENT, openRequested);
  }, []);
  const [revision, setRevision] = useState(0);
  const catalogRevision = useRef(0);
  const [installing, setInstalling] = useState(false);
  const fileInput = useRef<HTMLInputElement>(null);
  const live = useRef(true);
  useEffect(() => {
    live.current = true;
    return () => {
      live.current = false;
    };
  }, []);
  useEffect(() => {
    let disposed = false;
    const isCurrent = () => !disposed && revision === catalogRevision.current;
    setLoading(true);
    setError(null);
    void request<PluginCatalog>("get_plugin_catalog", configId)
      .then((value) => {
        if (
          value?.api_version !== 1 ||
          !Array.isArray(value.plugins) ||
          !Array.isArray(value.capabilities)
        )
          throw new PluginRequestError("unsupported", "Unsupported plugin API version");
        if (isCurrent()) setCatalog(value);
      })
      .catch((failure) => {
        if (isCurrent()) setError(failure);
      })
      .finally(() => {
        if (isCurrent()) setLoading(false);
      });
    return () => {
      disposed = true;
    };
  }, [configId, request, revision]);
  const refresh = useCallback(() => setRevision(++catalogRevision.current), []);
  const normalizedQuery = query.trim().toLocaleLowerCase();
  const entries: {
    id: string;
    name: string;
    description: string;
    plugin: PluginDescriptor | null;
  }[] = (catalog?.plugins ?? []).map((plugin) => ({
    id: plugin.id,
    name: pluginText(plugin.name, i18n.language) || plugin.id,
    description: pluginText(plugin.description, i18n.language),
    plugin,
  }));
  if (configId && (!loading || catalog) && !entries.some(({ id }) => id === AUTO_PUSH_PLUGIN_ID)) {
    entries.push({
      id: AUTO_PUSH_PLUGIN_ID,
      name: t("description.stage"),
      description: "",
      plugin: null,
    });
  }
  if (!entries.some(({ id }) => id === RESTORE_ARTWORK_PLUGIN_ID)) {
    entries.push({
      id: RESTORE_ARTWORK_PLUGIN_ID,
      name: t("plugins.restoreArtwork"),
      description: t("description.other.fhx"),
      plugin: null,
    });
  }
  entries.push({
    id: LEGACY_APPEARANCE_ID,
    name: t("plugins.legacy.title"),
    description: t("plugins.legacy.description"),
    plugin: null,
  });
  const plugins = entries.filter(({ id, name, description, plugin }) =>
    `${id} ${name} ${description} ${plugin?.author ?? ""}`
      .toLocaleLowerCase()
      .includes(normalizedQuery)
  );
  const selected = plugins.find((plugin) => plugin.id === selectedId) ?? plugins[0];
  const confirmationPlugin = catalog?.plugins.find(({ id }) => id === confirmation?.pluginId);
  const confirmationName = pluginText(confirmationPlugin?.name, i18n.language);
  const confirmationPending = Boolean(confirmationPlugin && busyPlugins.has(confirmationPlugin.id));
  const uninstall = confirmation?.kind === "uninstall";
  const selectedJob = selected ? (jobs[selected.id] ?? null) : null;
  const isPluginBusy = (id: string) =>
    busyPlugins.has(id) || (id === selected?.id && isJobActive(selectedJob));
  const toggleDisabled = (plugin: PluginDescriptor) =>
    !configId || plugin.state !== "available" || isPluginBusy(plugin.id);
  const openConfirmation = (pluginId: string, kind: PluginConfirmation["kind"]) => {
    setMutationError(null);
    setConfirmation({ pluginId, kind });
  };
  const closeConfirmation = () => {
    if (confirmationPending) return;
    setConfirmation(null);
    setMutationError(null);
  };
  const mutatePlugin = async (
    plugin: PluginDescriptor,
    operation: "toggle" | PluginConfirmation["kind"]
  ) => {
    if (operation === "uninstall" ? isPluginBusy(plugin.id) : toggleDisabled(plugin)) return;
    const finish = beginOperation(plugin.id);
    if (!finish) return;
    setMutationError(null);
    try {
      if (operation === "uninstall") {
        await request("uninstall_plugin", undefined, { plugin_id: plugin.id });
      } else {
        const trustCode = operation === "trust";
        const next = await request<PluginDescriptor>("set_plugin_enabled", configId, {
          plugin_id: plugin.id,
          enabled: trustCode || !plugin.enabled,
          ...(trustCode ? { trust_code: true } : {}),
        });
        if (live.current && next?.id === plugin.id) {
          setCatalog(
            (previous) =>
              previous && {
                ...previous,
                plugins: previous.plugins.map((item) => (item.id === plugin.id ? next : item)),
              }
          );
        }
      }
      if (live.current) {
        if (operation !== "toggle") setConfirmation(null);
        refresh();
      }
    } catch (failure) {
      if (live.current) setMutationError(failure);
    } finally {
      finish();
    }
  };
  const detailScroll = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const detail = detailScroll.current;
    if (!detail) return;
    detail.scrollTop = 0;
    if (sidebarTarget) {
      const page = detail.closest<HTMLElement>(".app-page-scroll");
      if (page) page.scrollTop = 0;
    }
  }, [selected?.id, sidebarTarget]);
  const install = async (file: File) => {
    setInstalling(true);
    setError(null);
    try {
      if (!file.size || file.size > 10 * 1024 * 1024) throw new Error(t("plugins.archiveSize"));
      if (await isLegacyPackFile(file)) {
        setQuery("");
        setSelectedId(LEGACY_APPEARANCE_ID);
        await useLegacyPack.getState().install(file);
        return;
      }
      const bytes = new Uint8Array(await file.arrayBuffer());
      await request("install_plugin", undefined, { filename: file.name }, bytes);
      if (live.current) refresh();
    } catch (failure) {
      if (live.current) setError(failure);
    } finally {
      if (live.current) setInstalling(false);
    }
  };
  const navigation = {
    plugins: plugins.map(({ id, name, plugin }) => ({
      id,
      name,
      installable: id === LEGACY_APPEARANCE_ID && !assets,
      enablement: plugin
        ? { checked: plugin.enabled, disabled: toggleDisabled(plugin) }
        : id === LEGACY_APPEARANCE_ID && assets
          ? { checked: legacyEnabled, disabled: legacyBusy }
          : undefined,
    })),
    selected: selected?.id ?? "",
    query,
    onQueryChange: setQuery,
    onSelect: setSelectedId,
    onToggle: (id: string) => {
      if (id === LEGACY_APPEARANCE_ID) {
        if (!assets || legacyBusy) return;
        setUiSettings((state) =>
          patchLegacyAppearance(state, { enabled: !state.legacyAppearance?.enabled })
        );
        return;
      }
      const plugin = catalog?.plugins.find((item) => item.id === id);
      if (!plugin || toggleDisabled(plugin)) return;
      if (plugin.source === "external" && !plugin.enabled && !plugin.trusted) {
        openConfirmation(id, "trust");
      } else {
        void mutatePlugin(plugin, "toggle");
      }
    },
  };
  return (
    <div className="plugin-workspace" data-plugin-workspace>
      <header className="flex shrink-0 flex-wrap items-center justify-between gap-3">
        <h1 className="text-2xl font-semibold tracking-tight">{t("plugins.title")}</h1>
        <div className="flex flex-wrap gap-2">
          <Button
            size="sm"
            className="text-xs"
            variant="outline"
            disabled={loading || installing}
            onClick={refresh}
          >
            <RefreshCw className={loading ? "animate-spin" : ""} />
            {t("plugins.refresh")}
          </Button>
          {catalog?.capabilities.includes("install") && (
            <Button
              size="sm"
              className="text-xs"
              variant="outline"
              disabled={installing}
              onClick={() => fileInput.current?.click()}
            >
              {installing ? <Loader2 className="animate-spin" /> : <Upload />}
              {t("plugins.install")}
            </Button>
          )}
          <input
            ref={fileInput}
            type="file"
            accept=".zip,application/zip"
            className="hidden"
            aria-label={t("plugins.install")}
            onChange={(event) => {
              const file = event.target.files?.[0];
              event.target.value = "";
              if (file) void install(file);
            }}
          />
        </div>
      </header>
      {error ? <ErrorNotice error={error} /> : null}
      {mutationError && !confirmationPlugin ? <ErrorNotice error={mutationError} /> : null}
      {catalog?.errors?.length ? (
        <div
          className="space-y-2 rounded-lg border border-border p-3 xl:max-h-28 xl:shrink-0 xl:overflow-y-auto xl:overscroll-contain"
          role="status"
          data-plugin-catalog-errors
        >
          {catalog.errors.map((issue, index) => (
            <p key={index} className="wrap-anywhere text-xs text-muted-foreground">
              {issue.plugin_id ? `${issue.plugin_id}: ` : ""}
              {issue.message}
            </p>
          ))}
        </div>
      ) : null}
      {loading && !catalog && selected?.id !== LEGACY_APPEARANCE_ID ? (
        <p role="status" className="flex items-center gap-2 text-sm text-muted-foreground">
          <Loader2 className="size-4 animate-spin" />
          {t("plugins.loading")}
        </p>
      ) : (
        <>
          {sidebarTarget && createPortal(<PluginNavigation {...navigation} />, sidebarTarget)}
          <div className={hideDesktopPicker ? "lg:hidden" : undefined}>
            <PluginNavigation {...navigation} compact />
          </div>
          {selected && (
            <div ref={detailScroll} className="plugin-detail-scroll" data-plugin-detail-scroll>
              {selected.id === LEGACY_APPEARANCE_ID ? (
                <LegacyAppearancePlugin />
              ) : selected.plugin ? (
                <PluginDetail
                  key={selected.id}
                  plugin={selected.plugin}
                  configId={configId}
                  profileName={profileName}
                  setActivePage={setActivePage}
                  request={request}
                  autosave={autosave}
                  busy={isPluginBusy(selected.id)}
                  beginOperation={beginOperation}
                  onUninstall={
                    catalog?.capabilities.includes("uninstall")
                      ? () => openConfirmation(selected.id, "uninstall")
                      : undefined
                  }
                  job={selectedJob}
                  onJob={onJob}
                  mailboxSnapshot={mailboxSnapshot}
                />
              ) : (
                <article
                  className="configuration-editor plugin-detail space-y-5"
                  data-plugin-detail={selected.id}
                >
                  <header className="flex min-w-0 flex-wrap items-baseline gap-x-3 gap-y-1">
                    <h2 className="text-2xl font-semibold tracking-tight">{selected.name}</h2>
                    <span className="min-w-0 truncate text-sm text-muted-foreground">
                      {profileName}
                    </span>
                  </header>
                  {!configId && (
                    <p className="text-sm text-muted-foreground">{t("plugins.chooseProfile")}</p>
                  )}
                  {selected.id === RESTORE_ARTWORK_PLUGIN_ID ? (
                    <RestoreArtworkPlugin profileId={configId} setActivePage={setActivePage} />
                  ) : (
                    configId && <StageConfig profileId={configId} setActivePage={setActivePage} />
                  )}
                </article>
              )}
            </div>
          )}
        </>
      )}
      {confirmation && confirmationPlugin && (
        <Modal
          isOpen
          onClose={closeConfirmation}
          title={uninstall ? t("plugins.uninstall") : t("plugins.trustTitle")}
          width={30}
        >
          <div className="space-y-4">
            {mutationError ? <ErrorNotice error={mutationError} /> : null}
            <p className="text-sm leading-relaxed">
              {uninstall
                ? t("plugins.uninstallConfirm", { name: confirmationName })
                : t("plugins.trustWarning", { name: confirmationName })}
            </p>
            <div className="flex flex-wrap justify-end gap-2">
              <Button variant="outline" disabled={confirmationPending} onClick={closeConfirmation}>
                {t("common.cancel")}
              </Button>
              <Button
                variant={uninstall ? "destructive" : "default"}
                disabled={
                  uninstall
                    ? isPluginBusy(confirmationPlugin.id)
                    : toggleDisabled(confirmationPlugin)
                }
                onClick={() => void mutatePlugin(confirmationPlugin, confirmation.kind)}
              >
                {confirmationPending ? <Loader2 className="animate-spin" /> : null}
                {uninstall ? t("plugins.uninstall") : t("plugins.trustEnable")}
              </Button>
            </div>
          </div>
        </Modal>
      )}
    </div>
  );
}

export function PluginsWorkspace(props: {
  configId?: string;
  profileName?: string;
  sidebarTarget?: HTMLElement | null;
  hideDesktopPicker?: boolean;
  setActivePage?: ProfileProps["setActivePage"];
  request?: PluginRequester;
  sessionKey?: string;
}) {
  return (
    <PluginsWorkspaceContent
      key={`${props.configId ?? "none"}:${props.sessionKey ?? "none"}`}
      {...props}
    />
  );
}

export default function PluginsPage({
  profileId,
  setActivePage,
  sidebarTarget,
}: ProfileProps & { sidebarTarget?: HTMLElement | null } = {}) {
  const { expanded } = useWindowLayout();
  const { activeProfile, profiles } = useApp();
  const profile = profileId ? profiles.find(({ id }) => id === profileId) : activeProfile;
  const connection = useWebSocketStore(pluginCommandConnection);
  const sessionId = useWebSocketStore((state) => state._session?.sessionId);
  const request = useCallback(
    <T,>(...args: Parameters<PluginRequester>): Promise<T> => {
      const current = useWebSocketStore.getState();
      if (!connection || !pluginCommandConnection(current))
        return Promise.reject(
          new PluginRequestError("connection_unavailable", "Command connection is unavailable")
        );
      if (
        pluginCommandConnection(current) !== connection ||
        current._session?.sessionId !== sessionId
      )
        return Promise.reject(
          new PluginRequestError("session_changed", "Authentication session changed")
        );
      return pluginRequest<T>(...args);
    },
    [connection, sessionId]
  );
  return (
    <PluginsWorkspace
      key={`${profile?.id ?? "none"}:${Boolean(connection)}:${sessionId ?? "none"}`}
      configId={profile?.id}
      profileName={profile?.name}
      sidebarTarget={sidebarTarget}
      hideDesktopPicker={expanded && Boolean(sidebarTarget)}
      setActivePage={setActivePage}
      sessionKey={sessionId}
      request={request}
    />
  );
}

import BuiltinToolForm from "./BuiltinToolForm";
import { ConfigurationGroup } from "@/components/configuration/ConfigurationControls";
import { StageActionButton, StageEditor } from "@/features/StageConfig";
import {
  AUTO_PUSH_ACTIONS,
  AUTO_PUSH_FIELDS,
  patchAutoPushDraft,
  readAutoPushDraft,
  type StageTask,
} from "@/features/autoPushSettings";
import { jsonRecord } from "@/shared/PluginTools";
import {
  pluginText,
  type JsonValue,
  type PluginAction,
  type PluginDescriptor,
} from "@/shared/Plugins";
import { useProfileTask } from "@/shared/useProfileTask";
import { useAppTranslation } from "@/shared/useAppTranslation";
import type { ProfileProps } from "@/types/app";

const stageFields = new Set<string>(Object.values(AUTO_PUSH_FIELDS));
const stageActions = new Set<string>(Object.values(AUTO_PUSH_ACTIONS));

export function isInlineAutoPushAction(action: PluginAction): boolean {
  return (
    stageActions.has(action.id) &&
    action.input_schema.type === "object" &&
    Object.keys(action.input_schema.properties ?? {}).length === 0
  );
}

export default function AutoPushEditor({
  profileId,
  plugin,
  value,
  setActivePage,
  disabled,
  blocked,
  pending,
  onRun,
  onChange,
  onInvalid,
}: {
  profileId: string;
  plugin: PluginDescriptor;
  value: JsonValue;
  setActivePage?: ProfileProps["setActivePage"];
  disabled: boolean;
  blocked: boolean;
  pending: string | null;
  onRun: (action: PluginAction) => void;
  onChange: (value: JsonValue) => void;
  onInvalid: (path: string, invalid: boolean) => void;
}) {
  const { t, language } = useAppTranslation();
  const nativeTask = useProfileTask<StageTask>(profileId, setActivePage);
  const actions = plugin.actions.filter(isInlineAutoPushAction);
  const additionalFields = Object.fromEntries(
    Object.entries(plugin.settings_schema.properties ?? {}).filter(([key]) => !stageFields.has(key))
  );
  const fields = jsonRecord(value);
  const additionalValues = Object.fromEntries(
    Object.entries(fields).filter(([key]) => !stageFields.has(key))
  );
  const stageValues = Object.fromEntries(
    Object.entries(fields).filter(([key]) => stageFields.has(key))
  );
  const currentPageActions = actions.filter(
    ({ id }) => id === "current_stage" || id === "current_story"
  );
  return (
    <>
      {nativeTask.pendingTask && (
        <p role="status" className="text-sm text-muted-foreground">
          {t("stage.executionPreparing")}
        </p>
      )}
      <StageEditor
        profileId={profileId}
        draft={readAutoPushDraft(value)}
        disabled={disabled || nativeTask.pendingTask !== null}
        onChange={(patch) => onChange(patchAutoPushDraft(value, patch))}
        renderAction={(task, label, options) => {
          if (task === "start_group_story" || task === "start_mini_story")
            return (
              <StageActionButton
                label={label}
                pending={nativeTask.pendingTask === task}
                onClick={() => void nativeTask.runTask(task)}
              />
            );
          const action = actions.find(({ id }) => id === AUTO_PUSH_ACTIONS[task]);
          return (
            action && (
              <StageActionButton
                label={label}
                compact={options?.compact}
                disabled={blocked || options?.blocked}
                pending={pending === action.id}
                onClick={() => onRun(action)}
              />
            )
          );
        }}
      >
        {currentPageActions.length > 0 && (
          <ConfigurationGroup title={t("plugins.autoPush.currentPage")}>
            <div className="stage-task-actions">
              {currentPageActions.map((action) => (
                <StageActionButton
                  key={action.id}
                  label={pluginText(action.name, language)}
                  disabled={blocked}
                  pending={pending === action.id}
                  onClick={() => onRun(action)}
                />
              ))}
            </div>
          </ConfigurationGroup>
        )}
        {Object.keys(additionalFields).length > 0 && (
          <ConfigurationGroup title={t("team")}>
            <BuiltinToolForm
              plugin={plugin}
              schema={{
                ...plugin.settings_schema,
                properties: additionalFields,
                description: undefined,
              }}
              value={additionalValues}
              disabled={disabled}
              onInvalid={onInvalid}
              onChange={(next) => onChange({ ...jsonRecord(next), ...stageValues })}
            />
          </ConfigurationGroup>
        )}
      </StageEditor>
    </>
  );
}

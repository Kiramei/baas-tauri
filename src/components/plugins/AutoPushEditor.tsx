import BuiltinToolForm from "./BuiltinToolForm";
import AutoPushTeamEditor from "./AutoPushTeamEditor";
import { ConfigurationGroup } from "@/components/configuration/ConfigurationControls";
import { StageActionButton, StageEditor } from "@/features/StageConfig";
import {
  AUTO_PUSH_ACTIONS,
  AUTO_PUSH_FIELDS,
  autoPushStageField,
  patchAutoPushDraft,
  readAutoPushDraft,
  type StageTask,
} from "@/features/autoPushSettings";
import { jsonRecord } from "@/shared/PluginTools";
import {
  pluginText,
  validatePluginValue,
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
  const keys = Object.keys(action.input_schema.properties ?? {});
  return (
    stageActions.has(action.id) &&
    action.input_schema.type === "object" &&
    (keys.length === 0 || (keys.length === 1 && keys[0] === autoPushStageField(action)))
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
  onRun: (action: PluginAction, input: JsonValue) => void;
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
  const { team_method, team_plan, ...otherFields } = additionalFields;
  const inlineTeams =
    team_method?.type === "string" &&
    team_method.enum?.includes("profile") &&
    team_method.enum.every((mode) => mode === "profile" || mode === "side" || mode === "preset") &&
    team_plan?.type === "array" &&
    team_plan.items?.type === "array" &&
    team_plan.items.items?.type === "string" &&
    team_plan.items.items.enum?.includes("unused");
  const schemaFields = inlineTeams ? otherFields : additionalFields;
  const additionalValues = Object.fromEntries(
    Object.entries(fields).filter(([key]) => Object.hasOwn(schemaFields, key))
  );
  const untouchedValues = Object.fromEntries(
    Object.entries(fields).filter(([key]) => !Object.hasOwn(schemaFields, key))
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
          if (
            task === "start_group_story" ||
            task === "start_mini_story" ||
            task === "start_event_recap_story"
          )
            return (
              <StageActionButton
                label={label}
                disabled={blocked}
                pending={nativeTask.pendingTask === task}
                onClick={() => void nativeTask.runTask(task)}
              />
            );
          const action = actions.find(({ id }) => id === AUTO_PUSH_ACTIONS[task]);
          if (!action) return null;
          const field = autoPushStageField(action);
          const input = field ? { [field]: fields[field] } : {};
          const invalidInput = validatePluginValue(action.input_schema, input).length > 0;
          return (
            <StageActionButton
              label={label}
              compact={options?.compact}
              disabled={blocked || options?.blocked || invalidInput}
              pending={pending === action.id}
              onClick={() => onRun(action, input)}
            />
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
                  onClick={() => onRun(action, {})}
                />
              ))}
            </div>
          </ConfigurationGroup>
        )}
        {Object.keys(additionalFields).length > 0 && (
          <ConfigurationGroup title={t("team")}>
            {inlineTeams && (
              <AutoPushTeamEditor
                methodSchema={team_method}
                planSchema={team_plan}
                values={fields}
                disabled={disabled}
                onChange={(patch) => onChange({ ...fields, ...patch })}
              />
            )}
            {Object.keys(schemaFields).length > 0 && (
              <BuiltinToolForm
                plugin={plugin}
                schema={{
                  ...plugin.settings_schema,
                  properties: schemaFields,
                  description: undefined,
                }}
                value={additionalValues}
                disabled={disabled}
                onInvalid={onInvalid}
                onChange={(next) => onChange({ ...untouchedValues, ...jsonRecord(next) })}
              />
            )}
          </ConfigurationGroup>
        )}
      </StageEditor>
    </>
  );
}

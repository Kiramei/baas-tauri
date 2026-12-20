import {
  ConfigurationRow,
  ConfigurationSelect,
} from "@/components/configuration/ConfigurationControls";
import { FormSelect } from "@/components/ui/FormSelect";
import { propertyKey } from "@/shared/I18nKeys";
import { pluginText, type JsonValue, type PluginSchema } from "@/shared/Plugins";
import { useAppTranslation } from "@/shared/useAppTranslation";

export default function AutoPushTeamEditor({
  methodSchema,
  planSchema,
  values,
  disabled,
  onChange,
}: {
  methodSchema: PluginSchema;
  planSchema: PluginSchema;
  values: Record<string, JsonValue>;
  disabled: boolean;
  onChange: (patch: Record<string, JsonValue>) => void;
}) {
  const { t, language } = useAppTranslation();
  const methodLabels: Record<string, string> = {
    profile: t("pluginTools.options.profile"),
    side: t("pluginTools.options.side"),
    preset: t("pluginTools.options.preset"),
  };
  const method = values.team_method ?? methodSchema.default ?? "profile";
  const side = method === "side";
  const plan = Array.isArray(values.team_plan) ? values.team_plan : [];
  const groupCount = side ? 1 : (planSchema.maxItems ?? 4);
  const slotCount = Math.min(side ? 4 : 5, planSchema.items?.maxItems ?? 5);
  const groups = Array.from({ length: groupCount }, (_, index) => index);
  const slots = Array.from({ length: slotCount }, (_, index) => index);
  const attributes = (planSchema.items?.items?.enum ?? []).filter(
    (attribute): attribute is string => typeof attribute === "string"
  );
  const options = attributes.map((value) => ({
    value,
    label: value === "unused" ? t("pluginTools.options.unused") : t(propertyKey(value)),
  }));
  const firstGroup = Array.isArray(plan[0]) ? plan[0] : [];
  const sideOverflow = side && (plan.length > 1 || firstGroup.length > slotCount);

  const setAttribute = (group: number, slot: number, attribute: string) => {
    const next = [...plan];
    while (next.length <= group) next.push(["unused"]);
    const row = Array.isArray(next[group]) ? [...next[group]] : [];
    while (row.length <= slot) row.push("unused");
    row[slot] = attribute;
    next[group] = row;
    onChange({ team_plan: next });
  };

  return (
    <>
      <ConfigurationSelect
        label={pluginText(methodSchema.title, language) || t("team.chooseMethod")}
        value={typeof method === "string" ? method : ""}
        options={(methodSchema.enum ?? [])
          .filter((mode): mode is string => typeof mode === "string")
          .map((mode) => ({ value: mode, label: methodLabels[mode] ?? mode }))}
        onChange={(team_method) => onChange({ team_method })}
        disabled={disabled}
      />
      {(side || method === "preset") && (
        <ConfigurationRow
          label={t("plugins.autoPush.teamAttributes")}
          className="configuration-row-stacked"
        >
          <div className="space-y-2">
            {groups.map((group) => {
              const row = Array.isArray(plan[group]) ? plan[group] : [];
              const groupLabel = t("plugins.autoPush.teamGroup", { group: group + 1 });
              return (
                <div
                  key={group}
                  className="flex min-w-0 flex-col gap-2 sm:flex-row sm:items-center"
                >
                  {!side && (
                    <span className="shrink-0 text-xs text-muted-foreground">{groupLabel}</span>
                  )}
                  <div className="flex min-w-0 flex-1 flex-wrap gap-2">
                    {slots.map((slot) => (
                      <FormSelect
                        key={slot}
                        value={typeof row[slot] === "string" ? row[slot] : "unused"}
                        ariaLabel={t("plugins.autoPush.teamSlot", {
                          group: group + 1,
                          slot: slot + 1,
                        })}
                        options={options}
                        className="min-w-20 flex-1"
                        disabled={disabled}
                        onChange={(attribute) => setAttribute(group, slot, attribute)}
                      />
                    ))}
                  </div>
                </div>
              );
            })}
            {sideOverflow && (
              <div className="flex flex-wrap items-center gap-2 pt-1">
                <p className="text-xs text-muted-foreground">{t("plugins.autoPush.sideLimit")}</p>
                <button
                  type="button"
                  className="configuration-action"
                  disabled={disabled}
                  onClick={() =>
                    onChange({
                      team_plan: firstGroup.length ? [firstGroup.slice(0, slotCount)] : [],
                    })
                  }
                >
                  {t("plugins.autoPush.keepSideSlots")}
                </button>
              </div>
            )}
          </div>
        </ConfigurationRow>
      )}
    </>
  );
}

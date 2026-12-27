import { Check } from "lucide-react";
import { ConfigurationInput } from "@/components/configuration/ConfigurationControls";
import { scheduleLevelKey } from "@/shared/I18nKeys";
import { lessonLevels, type LessonPlan } from "@/shared/LessonRegions";
import { useAppTranslation } from "@/shared/useAppTranslation";

export function LessonRegionTable({
  names,
  plan,
  onChange,
  previous,
}: {
  names: string[];
  plan: LessonPlan;
  onChange: (patch: Partial<LessonPlan>) => void;
  previous?: number[];
}) {
  const { t } = useAppTranslation();
  const tiers = plan.lesson_each_region_object_priority;
  return (
    <table className="w-full min-w-[320px] text-sm">
      <thead className="sticky top-0 z-10 bg-background text-xs text-muted-foreground">
        <tr className="border-b border-border">
          <th className="py-2 pr-2 text-left font-medium">{t("lesson.region")}</th>
          {lessonLevels.map((level) => (
            <th key={level} className="px-1 py-2 text-center font-medium">
              {t(scheduleLevelKey(level))}
            </th>
          ))}
          <th className="py-2 pl-2 font-medium">{t("lesson.times")}</th>
        </tr>
      </thead>
      <tbody>
        {names.map((name, index) => {
          const old = previous?.[index];
          return (
            <tr key={name} className="border-b border-border/60 last:border-0">
              <th scope="row" className="py-2 pr-2 text-left font-normal">
                {name}
                {old !== undefined && old !== index && (
                  <span className="block text-xs font-medium text-primary">
                    {old === -1 ? t("lessonReview.added") : `#${old + 1} → #${index + 1}`}
                  </span>
                )}
              </th>
              {lessonLevels.map((level) => (
                <td key={level} className="text-center">
                  <label className="relative inline-flex cursor-pointer items-center p-2">
                    <input
                      type="checkbox"
                      aria-label={`${name}: ${t(scheduleLevelKey(level))}`}
                      checked={tiers[index]?.includes(level) ?? false}
                      onChange={() =>
                        onChange({
                          lesson_each_region_object_priority: tiers.map((values, row) =>
                            row !== index
                              ? values
                              : values.includes(level)
                                ? values.filter((item) => item !== level)
                                : [...values, level]
                          ),
                        })
                      }
                      className="peer size-5 cursor-pointer appearance-none rounded-full border border-input bg-transparent checked:border-[var(--control-checked)] checked:bg-[var(--control-checked)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                    />
                    <Check
                      aria-hidden="true"
                      className="pointer-events-none absolute left-2.5 top-2.5 size-4 text-white opacity-0 peer-checked:opacity-100"
                    />
                  </label>
                </td>
              ))}
              <td className="py-2 pl-2">
                <ConfigurationInput
                  type="number"
                  aria-label={`${name}: ${t("lesson.times")}`}
                  min={0}
                  max={99}
                  value={plan.lesson_times[index] ?? 0}
                  className="ml-auto w-16"
                  onChange={(event) => {
                    const value = Number(event.target.value);
                    if (Number.isFinite(value))
                      onChange({
                        lesson_times: plan.lesson_times.map((count, row) =>
                          row === index ? Math.max(0, Math.min(99, Math.trunc(value))) : count
                        ),
                      });
                  }}
                />
              </td>
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}

import React, { useContext, useMemo, useState } from "react";
import { useAppTranslation } from "@/shared/useAppTranslation";
import { Plus, X } from "lucide-react";
import { Reorder } from "framer-motion";
import {
  ConfigurationGroup,
  ConfigurationRow,
  ConfigurationToggle,
} from "@/components/configuration/ConfigurationControls";
import StudentSelectorModal from "@/components/StudentSelectorModal";
import { useWebSocketStore } from "@/store/WebsocketStore";
import type { DynamicConfig } from "@/types/dynamic";
import { serverMap } from "@/shared/GlobalUtilities";
import { getLessonState, type LessonPlan } from "@/shared/LessonRegions";
import CButton from "@/components/ui/CButton";
import { OpenConfigReview } from "./ConfigReview";
import { LessonRegionTable } from "./LessonRegionTable";
import { useUISetting } from "@/context/UISettingsProvider";
import { useConfigurationDraft } from "@/shared/useConfigurationDraft";

type LessonConfigProps = {
  onClose: () => void;
  profileId?: string;
  settings?: Partial<DynamicConfig>;
  onChange?: (patch: Partial<DynamicConfig>) => Promise<void>;
};
type Draft = LessonPlan & {
  lesson_enableInviteFavorStudent: boolean;
  lesson_favorStudent: string[];
  lesson_relationship_first: boolean;
};

/** Student preferences and per-campus lesson rules share the same automatic draft. */
const LessonConfig: React.FC<LessonConfigProps> = ({ profileId }) => {
  const { t } = useAppTranslation();
  const lowPerformanceMode = useUISetting((settings) => settings.lowPerformanceMode);
  const settings = useWebSocketStore((state) => state.configStore[profileId!]);
  const staticConfig = useWebSocketStore((state) => state.staticStore);
  const openReview = useContext(OpenConfigReview);
  const regions = useMemo(() => getLessonState(settings, staticConfig), [settings, staticConfig]);
  const [showSelector, setShowSelector] = useState(false);
  const ext = useMemo<Draft>(
    () => ({
      lesson_enableInviteFavorStudent: settings.lesson_enableInviteFavorStudent ?? false,
      lesson_favorStudent: settings.lesson_favorStudent ?? [],
      lesson_relationship_first: settings.lesson_relationship_first ?? false,
      ...(regions.needsReview
        ? {
            lesson_region_catalog: regions.snapshot,
            lesson_times: regions.times,
            lesson_each_region_object_priority: regions.tiers,
          }
        : regions.suggested),
    }),
    [regions, settings]
  );
  const [draft, setDraft] = useConfigurationDraft(profileId!, "schedule", ext);
  return (
    <div className="space-y-6">
      <ConfigurationGroup title={t("schedule")}>
        <ConfigurationToggle
          label={t("lesson.enableFavorStudent")}
          description={t("configurationHelp.lessonFavorEnabled")}
          checked={draft.lesson_enableInviteFavorStudent}
          onChange={(value) =>
            setDraft((current) => ({ ...current, lesson_enableInviteFavorStudent: value }))
          }
        />
        <ConfigurationToggle
          label={t("lesson.relationshipFirst")}
          description={t("configurationHelp.lessonRelationshipFirst")}
          checked={draft.lesson_relationship_first}
          onChange={(value) =>
            setDraft((current) => ({ ...current, lesson_relationship_first: value }))
          }
        />
        {draft.lesson_enableInviteFavorStudent && (
          <ConfigurationRow
            label={t("lesson.favorStudent")}
            description={t("configurationHelp.lessonFavorOrder")}
            className="configuration-row-stacked"
          >
            <div className="max-w-full overflow-x-auto pb-1">
              <Reorder.Group
                axis="x"
                values={draft.lesson_favorStudent}
                onReorder={(values) =>
                  setDraft((current) => ({ ...current, lesson_favorStudent: values }))
                }
                className="flex min-w-max items-center gap-2"
              >
                {draft.lesson_favorStudent.map((name, index) => (
                  <Reorder.Item
                    key={name}
                    value={name}
                    layout={lowPerformanceMode ? undefined : true}
                    transition={{ duration: lowPerformanceMode ? 0 : 0.18 }}
                    className="flex cursor-grab items-center gap-2 rounded-full bg-secondary px-2.5 py-1 text-sm"
                  >
                    <span className="text-xs tabular-nums text-muted-foreground">{index + 1}</span>
                    <span>{name}</span>
                    <button
                      type="button"
                      aria-label={`${t("common.delete")}: ${name}`}
                      className="rounded-full p-0.5 text-muted-foreground hover:text-foreground"
                      onClick={() =>
                        setDraft((current) => ({
                          ...current,
                          lesson_favorStudent: current.lesson_favorStudent.filter(
                            (item) => item !== name
                          ),
                        }))
                      }
                    >
                      <X size={13} />
                    </button>
                  </Reorder.Item>
                ))}
                <button
                  type="button"
                  onClick={() => setShowSelector(true)}
                  className="inline-flex items-center gap-1 rounded-lg bg-secondary px-3 py-1.5 text-sm hover:bg-secondary/70"
                >
                  <Plus size={14} />
                  {t("common.add")}
                </button>
              </Reorder.Group>
            </div>
          </ConfigurationRow>
        )}
      </ConfigurationGroup>
      <ConfigurationGroup title={t("lesson.region")}>
        {regions.needsReview ? (
          <ConfigurationRow
            label={t("lessonReview.title")}
            description={t("lessonReview.paused")}
            className="configuration-row-action"
          >
            <CButton variant="secondary" onClick={() => openReview(profileId!, "lesson")}>
              {t("lessonReview.review")}
            </CButton>
          </ConfigurationRow>
        ) : (
          <ConfigurationRow
            label={t("configurationHelp.lessonRegionTable")}
            description={t("configurationHelp.lessonRegionTableHint")}
            className="configuration-row-stacked"
          >
            <div className="max-w-full overflow-x-auto">
              <LessonRegionTable
                names={regions.names}
                plan={draft}
                onChange={(patch) => setDraft((current) => ({ ...current, ...patch }))}
              />
            </div>
          </ConfigurationRow>
        )}
      </ConfigurationGroup>
      <StudentSelectorModal
        isOpen={showSelector}
        onClose={() => setShowSelector(false)}
        allStudents={staticConfig.student_names ?? []}
        selected={draft.lesson_favorStudent}
        onChange={(values) => setDraft((current) => ({ ...current, lesson_favorStudent: values }))}
        lang={serverMap[settings.server]}
      />
    </div>
  );
};
export default LessonConfig;

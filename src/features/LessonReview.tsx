import { useState } from "react";
import CButton from "@/components/ui/CButton";
import { Modal } from "@/components/ui/Modal";
import type { ReviewProfile } from "@/shared/ConfigReviews";
import { scheduleLevelKey } from "@/shared/I18nKeys";
import { lessonLevels, type LessonState } from "@/shared/LessonRegions";
import { buildServerOptions } from "@/shared/serverOptions";
import { useAppTranslation } from "@/shared/useAppTranslation";
import { LessonRegionTable } from "./LessonRegionTable";
import { useReviewSave } from "./useReviewSave";

export function LessonReviewDialog({
  review,
  count,
  onLater,
}: {
  review: ReviewProfile & { lesson: LessonState };
  count: number;
  onLater: () => void;
}) {
  const { t } = useAppTranslation();
  const { id, name, server, lesson } = review;
  const { names, snapshot, previous, unmatched } = lesson;
  const serverTitle = buildServerOptions(t, { selected: server }).find(
    (item) => item.value === server
  )?.label;
  const [plan, setPlan] = useState(lesson.suggested);
  const [confirmed, setConfirmed] = useState(false);
  const { save, saving, failed } = useReviewSave(id, "schedule");
  const added = names.filter((area) => !snapshot.includes(area));
  const manual = !snapshot.length || unmatched.length > 0;
  return (
    <Modal
      isOpen
      onClose={() => {
        if (!saving) onLater();
      }}
      title={t("lessonReview.title")}
      width="min(700px, 100%)"
    >
      <div className="configuration-editor">
        <p
          data-autofocus
          tabIndex={-1}
          className="mb-3 break-words text-sm font-medium outline-none"
        >
          {name} · {serverTitle ?? server}
          {count > 1 && ` · ${t("shopReview.pending", { count })}`}
        </p>
        <p className="text-sm text-muted-foreground">
          {snapshot.length ? t("lessonReview.matched") : t("lessonReview.manual")}
        </p>
        {snapshot.length > 0 && added.length > 0 && (
          <p className="mt-2 break-words rounded-lg bg-secondary px-3 py-2 text-sm font-medium">
            {t("lessonReview.newAreas", { names: added.join(", ") })}
          </p>
        )}
        <div className="mt-3 max-h-[48dvh] overflow-auto overscroll-contain" inert={saving}>
          {unmatched.length > 0 && (
            <div className="mb-3 rounded-lg border border-border p-3 text-sm">
              <p className="font-medium">{t("lessonReview.unmatched")}</p>
              <ul className="mt-1 space-y-1 text-xs text-muted-foreground">
                {unmatched.map((i) => {
                  const row = lesson.tiers[i];
                  const levels =
                    Array.isArray(row) && row.every((level) => lessonLevels.includes(level))
                      ? row.map((level) => t(scheduleLevelKey(level))).join(", ")
                      : JSON.stringify(row);
                  return (
                    <li key={i} className="break-words">
                      #{i + 1} {snapshot[i]} · {t("lesson.times")}{" "}
                      {JSON.stringify(lesson.times[i]) ?? "—"} · {levels || "—"}
                    </li>
                  );
                })}
              </ul>
            </div>
          )}
          <LessonRegionTable
            names={names}
            previous={snapshot.length ? previous : undefined}
            plan={plan}
            onChange={(patch) => {
              setPlan((current) => ({ ...current, ...patch }));
              setConfirmed(false);
            }}
          />
        </div>
        {manual && (
          <label className="mt-3 flex items-center gap-2 text-sm">
            <input
              type="checkbox"
              className="size-4"
              checked={confirmed}
              disabled={saving}
              onChange={(event) => setConfirmed(event.target.checked)}
            />
            {t("lessonReview.checked")}
          </label>
        )}
        {failed && (
          <p className="mt-2 text-sm text-destructive" role="alert">
            {t("configAdd.saveFailed")}
          </p>
        )}
        <div className="modal-footer">
          <p className="mr-auto flex-1 basis-full text-xs text-muted-foreground sm:basis-52">
            {t("lessonReview.paused")}
          </p>
          <CButton variant="secondary" disabled={saving} onClick={onLater}>
            {t("shopReview.later")}
          </CButton>
          <CButton disabled={saving || (manual && !confirmed)} onClick={() => save(plan)}>
            {saving ? t("shopReview.saving") : t("shopReview.save")}
          </CButton>
        </div>
      </div>
    </Modal>
  );
}

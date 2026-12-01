import React, { useEffect, useMemo, useState } from "react";
import {
  ConfigurationGroup,
  ConfigurationInput,
  ConfigurationRow,
  ConfigurationSelect,
} from "@/components/configuration/ConfigurationControls";
import { useAppTranslation } from "@/shared/useAppTranslation";
import { useWebSocketStore } from "@/store/WebsocketStore";
import { useConfigurationDraft } from "@/shared/useConfigurationDraft";
import {
  FINAL_RESTRICTION_MAX_STAGE,
  getFinalRestrictionSeason,
} from "@/features/finalRestrictionSeason";
import {
  isCopyClearUnit,
  normalizeFinalRestrictionConfig,
  type FinalRestrictionFormationMethod,
} from "@/features/issue528Config";

interface FinalRestrictionRlsConfigProps {
  profileId: string;
  onClose: () => void;
}
interface Draft {
  formationMethod: FinalRestrictionFormationMethod;
  maxUnavailableStudentCount: string;
  maxRefreshCount: string;
}
const FinalRestrictionRlsConfig: React.FC<FinalRestrictionRlsConfigProps> = ({ profileId }) => {
  const { t, language } = useAppTranslation();
  const settings = useWebSocketStore((state) => state.configStore[profileId]);
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 15_000);
    return () => window.clearInterval(timer);
  }, []);
  const season = getFinalRestrictionSeason(settings?.final_restriction_rls, now);
  const phaseLabels = {
    unrecorded: t("finalRestrictionRls.seasonUnrecorded"),
    active: t("finalRestrictionRls.seasonActive"),
    expired: t("finalRestrictionRls.seasonExpired"),
    offSeason: t("finalRestrictionRls.seasonOffSeason"),
  };
  const dates = useMemo(
    () => new Intl.DateTimeFormat(language, { dateStyle: "medium", timeStyle: "short" }),
    [language]
  );
  const initial = useMemo<Draft>(() => {
    const current = normalizeFinalRestrictionConfig(settings);
    return {
      ...current,
      maxUnavailableStudentCount: String(current.maxUnavailableStudentCount),
      maxRefreshCount: String(current.maxRefreshCount),
    };
  }, [settings]);
  const [draft, setDraft] = useConfigurationDraft(profileId, "finalRestrictionRls", initial, {
    serialize: (value) => {
      const unavailable = Number(value.maxUnavailableStudentCount);
      const refresh = Number(value.maxRefreshCount);
      if (
        !value.maxUnavailableStudentCount.trim() ||
        !Number.isInteger(unavailable) ||
        unavailable < 0 ||
        unavailable > 10 ||
        !value.maxRefreshCount.trim() ||
        !Number.isInteger(refresh) ||
        refresh < 0
      )
        return null;
      return {
        final_restriction_rls_employ_formation_method: value.formationMethod,
        final_restriction_rls_employ_formation_copy_clear_unit_max_unavailable_student_count:
          unavailable,
        final_restriction_rls_employ_formation_copy_clear_unit_max_refresh_count: refresh,
      };
    },
  });
  const copyClearEnabled = isCopyClearUnit(draft.formationMethod);
  return (
    <ConfigurationGroup title={t("finalRestrictionRls")}>
      <ConfigurationRow
        label={t("finalRestrictionRls.seasonStatus")}
        description={
          season.phase === "offSeason" && season.nextOpensAt === undefined
            ? t("finalRestrictionRls.seasonWaiting")
            : undefined
        }
      >
        <span className="block text-right text-sm">{phaseLabels[season.phase]}</span>
      </ConfigurationRow>
      {season.phase !== "unrecorded" && (
        <ConfigurationRow
          label={
            season.phase === "active"
              ? t("finalRestrictionRls.seasonHighestStage")
              : t("finalRestrictionRls.seasonPreviousHighestStage")
          }
        >
          <span className="text-sm font-medium tabular-nums">
            {season.highestStage === undefined
              ? "—"
              : `${season.highestStage} / ${FINAL_RESTRICTION_MAX_STAGE}`}
          </span>
        </ConfigurationRow>
      )}
      {season.endsAt !== undefined && (
        <ConfigurationRow
          label={
            season.startsAt === undefined
              ? t("finalRestrictionRls.seasonEnds")
              : t("finalRestrictionRls.seasonWindow")
          }
        >
          <span className="block text-right text-sm tabular-nums">
            {season.startsAt !== undefined && <>{dates.format(season.startsAt)} – </>}
            {dates.format(season.endsAt)}
          </span>
        </ConfigurationRow>
      )}
      {season.nextOpensAt !== undefined && (
        <ConfigurationRow label={t("finalRestrictionRls.seasonNextOpens")}>
          <span className="block text-right text-sm tabular-nums">
            {dates.format(season.nextOpensAt)}
          </span>
        </ConfigurationRow>
      )}
      <ConfigurationSelect
        label={t("finalRestrictionRls.formationMethod")}
        description={t("configurationHelp.finalMethod")}
        value={draft.formationMethod}
        onChange={(value) =>
          setDraft((previous) => ({
            ...previous,
            formationMethod: value as FinalRestrictionFormationMethod,
          }))
        }
        options={[
          { value: "default", label: t("finalRestrictionRls.useCurrentFormation") },
          { value: "copy_clear_unit", label: t("finalRestrictionRls.copyClearFormation") },
        ]}
      />
      <ConfigurationInput
        type="number"
        label={t("finalRestrictionRls.maxUnavailableStudentCount")}
        description={t("configurationHelp.finalUnavailable")}
        value={draft.maxUnavailableStudentCount}
        onChange={(event) =>
          setDraft((previous) => ({ ...previous, maxUnavailableStudentCount: event.target.value }))
        }
        min={0}
        max={10}
        disabled={!copyClearEnabled}
      />
      <ConfigurationInput
        type="number"
        label={t("finalRestrictionRls.maxRefreshCount")}
        description={t("configurationHelp.finalRefresh")}
        value={draft.maxRefreshCount}
        onChange={(event) =>
          setDraft((previous) => ({ ...previous, maxRefreshCount: event.target.value }))
        }
        min={0}
        disabled={!copyClearEnabled}
      />
      {!copyClearEnabled && (
        <p className="px-4 pb-4 text-xs leading-5 text-muted-foreground">
          {t("finalRestrictionRls.copyClearUnavailableHint")}
        </p>
      )}
    </ConfigurationGroup>
  );
};
export default FinalRestrictionRlsConfig;

import React, { useMemo } from "react";
import { Clock3 } from "lucide-react";
import {
  ConfigurationGroup,
  ConfigurationInput,
  ConfigurationSelect,
  ConfigurationToggle,
} from "@/components/configuration/ConfigurationControls";
import { useAppTranslation } from "@/shared/useAppTranslation";
import { useWebSocketStore } from "@/store/WebsocketStore";
import { useConfigurationDraft } from "@/shared/useConfigurationDraft";
import { epochSecondsToMs, serverMap } from "@/shared/GlobalUtilities";
import type { DynamicConfig, TotalAssaultStatus } from "@/types/dynamic";
import "@/components/configuration/configuration-forms.css";
import { hasConfigurationField } from "./upstreamConfig";
import {
  difficultyOptions,
  parseReserveTickets,
  readTotalAssaultConfig,
  serializeTotalAssaultConfig,
  totalAssaultDifficulties,
  totalAssaultMode,
  unfinishedAction,
} from "./totalAssault";

function TotalAssaultSeason({ status }: { status?: TotalAssaultStatus }) {
  const { t, language } = useAppTranslation();
  const dates = useMemo(
    () => new Intl.DateTimeFormat(language, { dateStyle: "medium", timeStyle: "short" }),
    [language]
  );
  const times = [
    [t("tactical.seasonStart"), epochSecondsToMs(status?.start_time)],
    [t("tactical.seasonEnd"), epochSecondsToMs(status?.end_time)],
    [t("tactical.rankRewardTime"), epochSecondsToMs(status?.rank_reward_claim_time)],
    [t("tactical.nextOpen"), epochSecondsToMs(status?.next_open_time)],
  ] as const;
  const hasTimes = times.some(([, time]) => time !== undefined);
  const active = status?.open === "open";
  const phase = active
    ? t("tactical.active")
    : status?.open === "off_season"
      ? t("tactical.offSeason")
      : t("tactical.unrecorded");

  return (
    <div className="settings-card @container mb-6" role="status">
      <div className="settings-block flex flex-wrap items-center gap-x-3 gap-y-1">
        <h3 className="text-[13px] font-semibold">{t("tactical.seasonStatus")}</h3>
        <span className="inline-flex items-center gap-1.5 text-xs">
          <span
            aria-hidden="true"
            className={`size-2 rounded-full ${active ? "bg-emerald-500" : "bg-muted-foreground"}`}
          />
          {phase}
        </span>
        {hasTimes && (
          <span className="ml-auto inline-flex items-center gap-1.5 text-xs text-muted-foreground">
            <Clock3 size={13} aria-hidden="true" />
            {t("tactical.localTime")}
          </span>
        )}
      </div>
      {hasTimes && (
        <dl className="settings-block grid grid-cols-2 gap-4 @min-[660px]:grid-cols-4">
          {times.map(([label, time]) => (
            <div key={label} className="min-w-0 wrap-anywhere">
              <dt className="text-xs text-muted-foreground">{label}</dt>
              <dd className="mt-1 text-[13px] font-medium tabular-nums">
                {time === undefined ? (
                  "—"
                ) : (
                  <time dateTime={new Date(time).toISOString()}>{dates.format(time)}</time>
                )}
              </dd>
            </div>
          ))}
        </dl>
      )}
    </div>
  );
}

interface TacticalConfigProps {
  profileId: string;
  onClose: () => void;
}

const TacticalConfig: React.FC<TacticalConfigProps> = ({ profileId }) => {
  const { t } = useAppTranslation();
  const settings: DynamicConfig = useWebSocketStore((state) => state.configStore[profileId]);
  const catalog = useWebSocketStore(
    (state) => state.staticStore.total_assault_difficulties?.[serverMap[settings.server]]
  );
  const initial = useMemo(() => readTotalAssaultConfig(settings), [settings]);
  const [draft, setDraft] = useConfigurationDraft(profileId, "tactical", initial, {
    serialize: (value) => serializeTotalAssaultConfig(value, settings),
  });
  const update = (changes: Partial<typeof draft>) =>
    setDraft((previous) => ({ ...previous, ...changes }));
  const field = (key: keyof typeof draft, description: string) =>
    hasConfigurationField(settings, key)
      ? { description }
      : { disabled: true, description: t("configurationHelp.backendUpdateRequired") };

  const mode = draft.totalForceFightMode;
  const legacy = !hasConfigurationField(settings, "totalForceFightMode");
  const showDifficulty = legacy
    ? hasConfigurationField(settings, "totalForceFightDifficulty")
    : mode !== "manual_only";
  const difficulties = totalAssaultDifficulties(catalog);
  const autoIndex = difficulties.indexOf(draft.totalForceFightDifficulty);
  const manualIndex = difficulties.indexOf(draft.totalForceFightManualDifficulty);
  const invalidTickets = parseReserveTickets(draft.totalForceFightReserveTickets) === null;
  const modeHelp = {
    manual_only: t("configurationHelp.tacticalManualOnly"),
    auto: t("configurationHelp.tacticalAuto"),
    manual_high: t("configurationHelp.tacticalManualHigh"),
  };

  return (
    <>
      <TotalAssaultSeason status={settings.total_assault} />
      <ConfigurationGroup title={t("tactical.battle")}>
        <ConfigurationSelect
          className="configuration-row-responsive"
          label={t("tactical.mode")}
          {...field("totalForceFightMode", modeHelp[mode])}
          value={legacy ? "" : mode}
          placeholder={t("tactical.legacy")}
          onChange={(value) => update({ totalForceFightMode: totalAssaultMode(value) })}
          options={[
            { value: "manual_only", label: t("tactical.manualOnly") },
            { value: "auto", label: t("tactical.auto") },
            { value: "manual_high", label: t("tactical.manualHigh") },
          ]}
        />
        {showDifficulty && (
          <ConfigurationSelect
            label={t("tactical.hardLevel")}
            {...field("totalForceFightDifficulty", t("configurationHelp.tacticalDifficulty"))}
            value={draft.totalForceFightDifficulty}
            onChange={(value) => update({ totalForceFightDifficulty: value })}
            options={difficultyOptions(difficulties, draft.totalForceFightDifficulty)}
          />
        )}
        {mode === "manual_high" && (
          <>
            <ConfigurationSelect
              label={t("tactical.manualDifficulty")}
              {...field(
                "totalForceFightManualDifficulty",
                manualIndex >= 0 && manualIndex <= autoIndex
                  ? t("configurationHelp.tacticalNoReserve")
                  : t("configurationHelp.tacticalManualDifficulty")
              )}
              value={draft.totalForceFightManualDifficulty}
              onChange={(value) => update({ totalForceFightManualDifficulty: value })}
              options={difficultyOptions(difficulties, draft.totalForceFightManualDifficulty)}
            />
            <ConfigurationInput
              type="number"
              min={-1}
              step={1}
              label={t("tactical.reserveTickets")}
              {...field(
                "totalForceFightReserveTickets",
                invalidTickets
                  ? t("tactical.invalidTickets")
                  : t("configurationHelp.tacticalReserveTickets")
              )}
              aria-invalid={invalidTickets}
              value={draft.totalForceFightReserveTickets}
              onChange={(event) => {
                const value = event.target.value;
                update({
                  totalForceFightReserveTickets: parseReserveTickets(value) === -1 ? "-1" : value,
                });
              }}
            />
          </>
        )}
        {mode !== "manual_only" && (
          <ConfigurationSelect
            className="configuration-row-responsive"
            label={t("tactical.unfinishedAction")}
            {...field(
              "totalForceFightUnfinishedAction",
              draft.totalForceFightUnfinishedAction === "cancel"
                ? t("configurationHelp.tacticalCancel")
                : t("configurationHelp.tacticalPause")
            )}
            value={draft.totalForceFightUnfinishedAction}
            onChange={(value) =>
              update({ totalForceFightUnfinishedAction: unfinishedAction(value) })
            }
            options={[
              { value: "pause", label: t("tactical.pause") },
              { value: "cancel", label: t("tactical.cancel") },
            ]}
          />
        )}
      </ConfigurationGroup>
      <ConfigurationGroup title={t("tactical.rewards")}>
        <ConfigurationToggle
          label={t("tactical.accumulatedReward")}
          {...field(
            "totalForceFightCollectAccumulatedReward",
            t("configurationHelp.tacticalAccumulatedReward")
          )}
          checked={draft.totalForceFightCollectAccumulatedReward}
          onChange={(value) => update({ totalForceFightCollectAccumulatedReward: value })}
        />
        <ConfigurationToggle
          label={t("tactical.seasonReward")}
          {...field(
            "totalForceFightCollectSeasonReward",
            t("configurationHelp.tacticalSeasonReward")
          )}
          checked={draft.totalForceFightCollectSeasonReward}
          onChange={(value) => update({ totalForceFightCollectSeasonReward: value })}
        />
      </ConfigurationGroup>
    </>
  );
};
export default TacticalConfig;

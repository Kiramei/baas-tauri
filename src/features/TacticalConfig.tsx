import React, { useMemo } from "react";
import {
  ConfigurationGroup,
  ConfigurationSelect,
} from "@/components/configuration/ConfigurationControls";
import { useAppTranslation } from "@/shared/useAppTranslation";
import { useWebSocketStore } from "@/store/WebsocketStore";
import { useConfigurationDraft } from "@/shared/useConfigurationDraft";
import { serverMap } from "@/shared/GlobalUtilities";

const DIFFICULTY_LABELS = new Map([
  ["NORMAL", "Normal"],
  ["HARD", "Hard"],
  ["VERYHARD", "VeryHard"],
  ["HARDCORE", "Hardcore"],
  ["EXTREME", "Extreme"],
  ["INSANE", "Insane"],
  ["TORMENT", "Torment"],
  ["LUNATIC", "Lunatic"],
]);

interface TacticalConfigProps {
  profileId?: string;
  onClose: () => void;
}
const TacticalConfig: React.FC<TacticalConfigProps> = ({ profileId }) => {
  const { t } = useAppTranslation();
  const settings = useWebSocketStore((state) => state.configStore[profileId!]);
  const staticConfig = useWebSocketStore((state) => state.staticStore);
  const initial = useMemo(
    () => ({ totalForceFightDifficulty: String(settings.totalForceFightDifficulty ?? "") }),
    [settings]
  );
  const difficulties = staticConfig.total_assault_difficulties?.[serverMap[settings.server]];
  const [draft, setDraft] = useConfigurationDraft(profileId!, "tactical", initial);
  const available = new Set(
    Array.isArray(difficulties)
      ? difficulties.filter((value): value is string => typeof value === "string" && value !== "")
      : []
  );
  if (draft.totalForceFightDifficulty) available.add(draft.totalForceFightDifficulty);
  const options = Array.from(available, (value) => ({
    value,
    label: DIFFICULTY_LABELS.get(value) ?? value,
  }));
  return (
    <ConfigurationGroup title={t("tactical")}>
      <ConfigurationSelect
        label={t("tactical.hardLevel")}
        description={t("configurationHelp.tacticalDifficulty")}
        value={draft.totalForceFightDifficulty}
        onChange={(value) => setDraft({ totalForceFightDifficulty: value })}
        options={options}
      />
    </ConfigurationGroup>
  );
};
export default TacticalConfig;

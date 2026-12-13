import { LoaderCircle, Play } from "lucide-react";
import {
  ConfigurationGroup,
  ConfigurationRow,
} from "@/components/configuration/ConfigurationControls";
import { useAppTranslation } from "@/shared/useAppTranslation";
import { useProfileTask } from "@/shared/useProfileTask";
import type { ProfileProps } from "@/types/app";

export const RESTORE_ARTWORK_PLUGIN_ID = "baas.restore-artwork";

export default function RestoreArtworkPlugin({ profileId, setActivePage }: ProfileProps) {
  const { t } = useAppTranslation();
  const { pendingTask, runTask } = useProfileTask(profileId ?? "", setActivePage);

  return (
    <ConfigurationGroup title={t("plugins.actions")}>
      <ConfigurationRow
        label={t("other.fhx")}
        description={t("description.other.fhx")}
        className="configuration-row-action"
      >
        <button
          type="button"
          className="configuration-action"
          disabled={!profileId || pendingTask !== null}
          aria-busy={pendingTask !== null}
          onClick={() => void runTask("start_fhx")}
        >
          {pendingTask ? (
            <LoaderCircle size={13} className="animate-spin" aria-hidden="true" />
          ) : (
            <Play size={13} aria-hidden="true" />
          )}
          {t("common.execute")}
        </button>
      </ConfigurationRow>
    </ConfigurationGroup>
  );
}

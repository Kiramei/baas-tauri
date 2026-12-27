import { ArrowUpRight } from "lucide-react";
import { useApp } from "@/context/AppContext";
import LegacyAppearancePlugin, {
  LegacyAppearanceToggle,
} from "@/components/plugins/LegacyAppearancePlugin";
import { LEGACY_APPEARANCE_ID } from "@/shared/LegacyAppearance";
import { useLegacyPack } from "@/shared/useLegacyAppearance";
import { requestPluginOpen } from "@/shared/Plugins";
import { useAppTranslation } from "@/shared/useAppTranslation";
import { Button } from "@/components/ui/Button";
import { SettingsGroup } from "./SettingsControls";

export function LegacyAppearanceEntry() {
  const { t } = useAppTranslation();
  const { activeProfile } = useApp();
  const installed = useLegacyPack((state) => !!state.assets);
  // On Android the plugin catalog lives inside a profile-specific configuration page.
  if (__WITH_ANDROID__ && !activeProfile) return <LegacyAppearancePlugin />;
  return (
    <SettingsGroup title={t("plugins.legacy.title")}>
      {installed ? (
        <LegacyAppearanceToggle />
      ) : (
        <p className="settings-description pt-3">{t("plugins.legacy.description")}</p>
      )}
      <div className="py-2">
        <Button
          variant="ghost"
          size="sm"
          className="-ml-2 text-xs text-muted-foreground"
          onClick={() => requestPluginOpen(LEGACY_APPEARANCE_ID)}
        >
          {installed ? t("plugins.settings") : t("plugins.legacy.view")}
          <ArrowUpRight className="size-4" aria-hidden="true" />
        </Button>
      </div>
    </SettingsGroup>
  );
}

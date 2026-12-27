import { useRef, useState } from "react";
import { Download, ImagePlus, Loader2, PackageOpen, RotateCcw, Trash2 } from "lucide-react";
import { useSetUISettings, useUISetting } from "@/context/UISettingsProvider";
import {
  BANNER_WIDTHS,
  DEFAULT_LEGACY_APPEARANCE,
  LEGACY_APPEARANCE_ID,
  PACK_FILENAME,
  PACK_SIZE,
  PACK_VERSION,
  patchLegacyAppearance,
  type LegacyAppearance,
} from "@/shared/LegacyAppearance";
import type { LegacyAssets } from "@/shared/LegacyAppearancePack";
import { useLegacyPack } from "@/shared/useLegacyAppearance";
import { useAppTranslation } from "@/shared/useAppTranslation";
import { LocalImagePicker } from "@/components/settings/LocalImagePicker";
import {
  SettingsGroup,
  SettingsSelect,
  SettingsToggle,
} from "@/components/settings/SettingsControls";
import { Button, buttonVariants } from "@/components/ui/Button";
import { Modal } from "@/components/ui/Modal";
import { LegacyBanner } from "./LegacyBanner";

export function LegacyAppearanceToggle() {
  const { t } = useAppTranslation();
  const enabled = useUISetting((state) => state.legacyAppearance?.enabled ?? false);
  const setUiSettings = useSetUISettings();
  return (
    <SettingsToggle
      label={t("plugins.legacy.enable")}
      description={t("plugins.legacy.description")}
      checked={enabled}
      onChange={(value) =>
        setUiSettings((state) => patchLegacyAppearance(state, { enabled: value }))
      }
    />
  );
}

export default function LegacyAppearancePlugin() {
  const { t } = useAppTranslation();
  const { assets, busy, damaged, failed, install, uninstall } = useLegacyPack();
  const [confirming, setConfirming] = useState(false);
  const picker = useRef<HTMLInputElement>(null);
  const setUiSettings = useSetUISettings();
  const remove = async () => {
    if (await uninstall()) {
      setUiSettings((state) => ({ ...state, legacyAppearance: undefined }));
    }
    setConfirming(false);
  };

  return (
    <article
      className="configuration-editor plugin-detail space-y-5"
      data-plugin-detail={LEGACY_APPEARANCE_ID}
    >
      <header className="space-y-1">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h2 className="text-2xl font-semibold tracking-tight">{t("plugins.legacy.title")}</h2>
          {(assets || damaged) && (
            <Button variant="outline" size="sm" disabled={busy} onClick={() => setConfirming(true)}>
              <Trash2 aria-hidden="true" />
              {t("plugins.uninstall")}
            </Button>
          )}
        </div>
        <p className="text-sm text-muted-foreground">{t("plugins.legacy.local")}</p>
      </header>
      {failed && (
        <p role="alert" className="text-sm text-destructive">
          {t("plugins.legacy.failed")}
        </p>
      )}
      {assets ? (
        <LegacyAppearanceSettings assets={assets} />
      ) : (
        <div className="settings-card" aria-busy={busy}>
          <div className="settings-block space-y-3">
            <div className="flex flex-wrap items-center gap-2">
              <strong className="text-sm">{t("plugins.legacy.notInstalled")}</strong>
              <span className="text-xs text-muted-foreground">
                {t("plugins.legacy.pack", {
                  version: PACK_VERSION,
                  size: Math.ceil(PACK_SIZE / 1024),
                })}
              </span>
            </div>
            <p className="text-sm">{t("plugins.legacy.description")}</p>
            <div className="flex flex-wrap gap-2">
              <Button size="sm" disabled={busy} onClick={() => void install()}>
                {busy ? <Loader2 className="animate-spin" /> : <Download aria-hidden="true" />}
                {t("plugins.legacy.install")}
              </Button>
              <Button
                variant="outline"
                size="sm"
                disabled={busy}
                onClick={() => picker.current?.click()}
              >
                <PackageOpen aria-hidden="true" />
                {t("plugins.legacy.offline")}
              </Button>
              <input
                ref={picker}
                type="file"
                className="hidden"
                accept=".zip,application/zip"
                aria-label={t("plugins.legacy.offline")}
                onChange={(event) => {
                  const file = event.target.files?.[0];
                  event.target.value = "";
                  if (file) void install(file);
                }}
              />
            </div>
            <p className="break-all text-xs text-muted-foreground">{PACK_FILENAME}</p>
          </div>
        </div>
      )}
      {confirming && (
        <Modal
          isOpen
          onClose={() => setConfirming(false)}
          title={t("plugins.uninstall")}
          width={30}
        >
          <p className="text-sm leading-relaxed">{t("plugins.legacy.confirm")}</p>
          <div className="mt-4 flex flex-wrap justify-end gap-2">
            <Button variant="outline" disabled={busy} onClick={() => setConfirming(false)}>
              {t("common.cancel")}
            </Button>
            <Button variant="destructive" disabled={busy} onClick={() => void remove()}>
              {t("plugins.uninstall")}
            </Button>
          </div>
        </Modal>
      )}
    </article>
  );
}

function LegacyAppearanceSettings({ assets }: { assets: LegacyAssets }) {
  const { t } = useAppTranslation();
  const appearance = useUISetting((state) => state.legacyAppearance ?? DEFAULT_LEGACY_APPEARANCE);
  const setUiSettings = useSetUISettings();
  const update = (patch: Partial<LegacyAppearance>) =>
    setUiSettings((state) => patchLegacyAppearance(state, patch));
  return (
    <>
      {(!appearance.enabled || appearance.banner) && (
        <LegacyBanner appearance={{ ...appearance, assets }} />
      )}
      <div className="settings-card">
        <LegacyAppearanceToggle />
        {appearance.enabled && (
          <>
            <SettingsToggle
              label={t("plugins.legacy.blue")}
              checked={appearance.blueAccent}
              onChange={(blueAccent) => update({ blueAccent })}
            />
            <SettingsToggle
              label={t("plugins.legacy.cards")}
              checked={appearance.categoryCards}
              onChange={(categoryCards) => update({ categoryCards })}
            />
          </>
        )}
      </div>

      {appearance.enabled && (
        <>
          <SettingsGroup title={t("plugins.legacy.banner")}>
            <SettingsToggle
              label={t("plugins.legacy.showBanner")}
              checked={appearance.banner}
              onChange={(banner) => update({ banner })}
            />
            {appearance.banner && (
              <>
                <SettingsSelect
                  label={t("plugins.legacy.position")}
                  value={appearance.bannerPosition}
                  options={[
                    { value: "top", label: t("plugins.legacy.top") },
                    { value: "beforeLogs", label: t("plugins.legacy.beforeLogs") },
                  ]}
                  onChange={(position) =>
                    update({ bannerPosition: position === "top" ? "top" : "beforeLogs" })
                  }
                />
                <SettingsSelect
                  label={t("plugins.legacy.width")}
                  value={String(appearance.bannerWidth)}
                  options={BANNER_WIDTHS.map((size) => ({
                    value: String(size),
                    label: `${size}%`,
                  }))}
                  onChange={(size) => update({ bannerWidth: Number(size) })}
                />
                <div className="settings-block">
                  <div className="flex flex-wrap gap-2">
                    <LocalImagePicker
                      label={t("plugins.legacy.choose")}
                      className={buttonVariants({ size: "sm", variant: "outline" })}
                      onSelect={(bannerImage) => update({ bannerImage })}
                    >
                      <ImagePlus aria-hidden="true" />
                    </LocalImagePicker>
                    {appearance.bannerImage && (
                      <Button
                        variant="ghost"
                        size="sm"
                        onClick={() => update({ bannerImage: null })}
                      >
                        <RotateCcw aria-hidden="true" />
                        {t("plugins.legacy.restore")}
                      </Button>
                    )}
                  </div>
                  <p className="settings-description mt-2">{t("plugins.legacy.imageHint")}</p>
                </div>
              </>
            )}
          </SettingsGroup>
          <SettingsGroup title={t("plugins.homeEditor.assets")}>
            <SettingsToggle
              label={t("plugins.legacy.icons")}
              checked={appearance.assetIcons}
              onChange={(assetIcons) => update({ assetIcons })}
            />
            <SettingsToggle
              label={t("plugins.legacy.time")}
              description={t("plugins.legacy.timeHint")}
              checked={appearance.relativeTime}
              onChange={(relativeTime) => update({ relativeTime })}
            />
          </SettingsGroup>
        </>
      )}
    </>
  );
}

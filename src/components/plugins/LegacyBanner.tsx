import { useAppTranslation } from "@/shared/useAppTranslation";
import type { LegacyAssets } from "@/shared/LegacyAppearancePack";
import type { LegacyAppearance } from "@/shared/LegacyAppearance";

export function LegacyBanner({
  appearance,
  order,
}: {
  appearance: LegacyAppearance & { assets: LegacyAssets };
  order?: number;
}) {
  const { t } = useAppTranslation();
  const { bannerImage, bannerWidth } = appearance;
  return (
    <div
      className="mx-auto min-w-0 shrink-0 overflow-hidden rounded-[14px]"
      style={{ width: `${bannerWidth}%`, order }}
      data-legacy-banner
    >
      {/* Reserve the full 1920 × 450 composition even in older Android WebViews. */}
      <div className="relative pt-[23.4375%]">
        <img
          alt={bannerImage ? "" : t("plugins.legacy.greeting")}
          src={bannerImage ?? appearance.assets.banner}
          className="absolute inset-0 size-full object-cover"
          draggable={false}
        />
      </div>
    </div>
  );
}

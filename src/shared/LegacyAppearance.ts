import type { UISettings } from "@/types/app";

// A client-only namespace keeps local preferences separate from API v1 package IDs.
export const LEGACY_APPEARANCE_ID = "client:legacy-ui";
export const PACK_VERSION = "1.0.0";
export const PACK_FILENAME = `baas-legacy-ui-${PACK_VERSION}.zip`;
export const PACK_SIZE = 538494;
export const BA_BLUE = "#128afa";

export interface LegacyAppearance {
  enabled: boolean;
  blueAccent: boolean;
  banner: boolean;
  bannerImage: string | null;
  bannerWidth: number;
  bannerPosition: "top" | "beforeLogs";
  categoryCards: boolean;
  assetIcons: boolean;
  relativeTime: boolean;
}

export const DEFAULT_LEGACY_APPEARANCE: LegacyAppearance = {
  enabled: false,
  blueAccent: true,
  banner: true,
  bannerImage: null,
  bannerWidth: 100,
  bannerPosition: "top",
  categoryCards: true,
  assetIcons: true,
  relativeTime: true,
};

export const IMAGE_LIMIT_BYTES = 5 * 1024 * 1024;
export const BANNER_WIDTHS = [60, 80, 100] as const;

/** Never turn a persisted path or remote URL into a banner request. */
export function readLegacyAppearance(value?: Partial<LegacyAppearance> | null): LegacyAppearance {
  const defaults = DEFAULT_LEGACY_APPEARANCE;
  if (!value || typeof value !== "object") return defaults;
  const { bannerImage, bannerWidth } = value;
  return {
    enabled: value.enabled === true,
    blueAccent: value.blueAccent !== false,
    banner: value.banner !== false,
    bannerImage:
      typeof bannerImage === "string" &&
      bannerImage.length <= Math.ceil(IMAGE_LIMIT_BYTES / 3) * 4 + 24 &&
      /^data:image\/(?:png|jpeg|webp|gif);base64,[A-Za-z0-9+/]+=*$/.test(bannerImage)
        ? bannerImage
        : null,
    bannerWidth: BANNER_WIDTHS.find((size) => size === bannerWidth) ?? defaults.bannerWidth,
    bannerPosition: value.bannerPosition === "beforeLogs" ? "beforeLogs" : "top",
    categoryCards: value.categoryCards !== false,
    assetIcons: value.assetIcons !== false,
    relativeTime: value.relativeTime !== false,
  };
}

export function effectiveThemeColor(settings: UISettings, installed: boolean) {
  const appearance = settings.legacyAppearance;
  return installed && appearance?.enabled && appearance.blueAccent ? BA_BLUE : settings.themeColor;
}

export function patchLegacyAppearance(
  settings: UISettings,
  patch: Partial<LegacyAppearance>
): UISettings {
  return {
    ...settings,
    legacyAppearance: { ...(settings.legacyAppearance ?? DEFAULT_LEGACY_APPEARANCE), ...patch },
  };
}

/** Keep the user's original color until they explicitly pick another one. */
export function changeThemeColor(
  settings: UISettings,
  themeColor: string,
  installed: boolean
): UISettings {
  if (themeColor === effectiveThemeColor(settings, installed).toLowerCase()) return settings;
  const next = { ...settings, themeColor };
  return installed && settings.legacyAppearance?.enabled && settings.legacyAppearance.blueAccent
    ? patchLegacyAppearance(next, { blueAccent: false })
    : next;
}

export const LEGACY_EXACT_REDIRECTS: Readonly<Record<string, string>> = {
  "usage_doc/install/windows": "/docs/zh/guide/install/",
  "usage_doc/install/macos_linux": "/docs/zh/guide/install/",
  "usage_doc/install/choose_platform": "/docs/zh/guide/install/",
  "usage_doc/install/setup_config": "/docs/zh/reference/setup-toml/",
  "usage_doc/downloads": "/docs/zh/guide/install/",
  "usage_doc/guide": "/docs/zh/reference/usb-android-adb/",
  "usage_doc/config": "/docs/zh/guide/configuration/",
  "usage_doc/features": "/docs/zh/features/profile/",
  "usage_doc/activity": "/docs/zh/features/stages/",
  "usage_doc/pc_platform_setting": "/docs/zh/features/pc-platform/",
  "usage_doc/update": "/docs/zh/features/update/",
  "usage_doc/cli": "/docs/zh/reference/cli-service/",
  "usage_doc/faq": "/docs/zh/reference/troubleshooting/",
  "usage_doc/report": "/docs/zh/reference/report-uninstall/",
  "usage_doc/uninstall": "/docs/zh/reference/report-uninstall/",
  "usage_doc/destroyer": "/docs/zh/reference/report-uninstall/",
  "usage_doc/telegram_push": "/docs/zh/reference/telegram-push-guide/",
  "usage_doc/qq_group_regulation": "/docs/zh/reference/community/",
  "usage_doc/api-examples": "/docs/zh/reference/backend-service/",
  "plugin_system": "/docs/zh/reference/plugin-v1-spec/",
  "thanks": "/docs/zh/reference/credits/",
  "i18n": "/docs/zh/reference/development/",
  "develop_doc/service_mode": "/docs/zh/reference/cli-service/",
  "develop_doc/docs": "/docs/zh/reference/development/",
  "develop_doc/commit_history": "/docs/zh/reference/commit-history-manifest/",
  "develop_doc/develop": "/docs/zh/reference/backend-development/",
  "develop_doc/develop_guide": "/docs/zh/reference/backend-development/",
  "develop_doc/develop_format": "/docs/zh/reference/backend-repo-conventions/",
  "develop_doc/env": "/docs/zh/reference/backend-development/",
  "develop_doc/log": "/docs/zh/reference/backend-development/",
  "develop_doc/script/baas_cpp": "/docs/zh/reference/auto-fight-dev/",
  "develop_doc/script/baas_yolo_detection": "/docs/zh/reference/auto-fight-dev/",
  "develop_doc/script/ocr": "/docs/zh/reference/auto-fight-dev/",
  "develop_doc/script/game_feature": "/docs/zh/reference/auto-fight-dev/",
};

export const LEGACY_PREFIX_REDIRECTS: ReadonlyArray<readonly [string, string]> = [
  ["develop_doc/script/auto_fight", "/docs/zh/reference/auto-fight-dev/"],
  ["develop_doc/", "/docs/zh/reference/backend-development/"],
  ["usage_doc/install/", "/docs/zh/guide/install/"],
  ["usage_doc/", "/docs/zh/"],
];

function normalizeLegacyKey(pathname: string, basePath: string): string | null {
  let path = pathname;
  if (basePath) {
    if (path === basePath) path = "/";
    else if (path.startsWith(`${basePath}/`)) path = path.slice(basePath.length);
  }
  try {
    path = decodeURIComponent(path);
  } catch {
    return null;
  }
  path = path.replace(/\/{2,}/g, "/").replace(/^\/+/, "").replace(/\/+$/, "");
  if (!path) return null;
  path = path.replace(/\.html$/i, "");
  return path.toLowerCase();
}

/** Maps retired VitePress baas.wiki paths to their current Fumadocs destinations. */
export function resolveLegacyRedirect(pathname: string, basePath = ""): string | null {
  const key = normalizeLegacyKey(pathname, basePath);
  if (!key) return null;

  const exact = LEGACY_EXACT_REDIRECTS[key];
  if (exact) return `${basePath}${exact}`;

  for (const [prefix, target] of LEGACY_PREFIX_REDIRECTS) {
    if (key.startsWith(prefix)) return `${basePath}${target}`;
  }
  return null;
}

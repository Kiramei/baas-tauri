import { describe, expect, test } from "bun:test";
import { existsSync } from "node:fs";
import {
  LEGACY_EXACT_REDIRECTS,
  LEGACY_PREFIX_REDIRECTS,
  resolveLegacyRedirect,
} from "../lib/legacy-redirects";

const contentRoot = new URL("../content/docs/", import.meta.url);

function routeExists(target: string): boolean {
  const match = /^\/docs\/(zh|en)\/(.*)$/.exec(target);
  if (!match) return false;
  const [, locale, rest] = match;
  const slug = rest.replace(/\/+$/, "");
  if (!slug) return existsSync(new URL(`${locale}/index.mdx`, contentRoot));
  return (
    existsSync(new URL(`${locale}/${slug}.mdx`, contentRoot)) ||
    existsSync(new URL(`${locale}/${slug}/index.mdx`, contentRoot))
  );
}

describe("legacy baas.wiki redirect rules", () => {
  test.each([
    ["/usage_doc/install/Windows.html", "", "/docs/zh/guide/install/"],
    ["/usage_doc/install/MacOS_Linux", "", "/docs/zh/guide/install/"],
    ["/usage_doc/install/setup_config.html", "", "/docs/zh/reference/setup-toml/"],
    ["/usage_doc/update.html", "", "/docs/zh/features/update/"],
    ["/usage_doc/report.html", "", "/docs/zh/reference/report-uninstall/"],
    ["/usage_doc/CLI.html", "", "/docs/zh/reference/cli-service/"],
    ["/usage_doc/pc_platform_setting/", "", "/docs/zh/features/pc-platform/"],
    ["/usage_doc/guide.html", "", "/docs/zh/reference/usb-android-adb/"],
    ["/usage_doc/telegram_push.html", "", "/docs/zh/reference/telegram-push-guide/"],
    ["/usage_doc/qq_group_regulation.html", "", "/docs/zh/reference/community/"],
    ["/PLUGIN_SYSTEM.html", "", "/docs/zh/reference/plugin-v1-spec/"],
    ["/thanks.html", "", "/docs/zh/reference/credits/"],
    ["/develop_doc/commit_history.html", "", "/docs/zh/reference/commit-history-manifest/"],
    ["/develop_doc/develop_format.html", "", "/docs/zh/reference/backend-repo-conventions/"],
    ["/develop_doc/script/auto_fight.html", "", "/docs/zh/reference/auto-fight-dev/"],
    ["/develop_doc/script/auto_fight_action_skill.html", "", "/docs/zh/reference/auto-fight-dev/"],
    ["/develop_doc/script/BAAS_Cpp.html", "", "/docs/zh/reference/auto-fight-dev/"],
    ["/develop_doc/script/config.html", "", "/docs/zh/reference/backend-development/"],
    ["/develop_doc/service_mode.html", "", "/docs/zh/reference/cli-service/"],
    ["/baas-tauri/usage_doc/update.html", "/baas-tauri", "/baas-tauri/docs/zh/features/update/"],
    ["/unknown/nonexistent-page", "", null],
    ["/", "", null],
  ])("resolves %p with basePath %p -> %p", (pathname, basePath, expected) => {
    expect(resolveLegacyRedirect(pathname, basePath)).toBe(expected);
  });

  test("every redirect destination matches an existing documentation page", () => {
    const destinations = new Set<string>([
      ...Object.values(LEGACY_EXACT_REDIRECTS),
      ...LEGACY_PREFIX_REDIRECTS.map(([, destination]) => destination),
    ]);
    for (const destination of destinations) {
      expect(routeExists(destination), destination).toBe(true);
    }
  });
});

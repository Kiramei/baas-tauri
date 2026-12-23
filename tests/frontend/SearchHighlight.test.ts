import { readFileSync } from "node:fs";
import { describe, expect, test } from "bun:test";
import {
  CONFIGURATION_SEARCH_SPOTLIGHT_SELECTOR,
  isWebKitUserAgent,
  resolveSearchSpotlightTarget,
  SETTINGS_SEARCH_SPOTLIGHT_SELECTOR,
  supportsNativeSearchHighlights,
  type SearchHighlightWindow,
} from "../../src/shared/SearchHighlight";

const readRepoFile = (relativePath: string) =>
  readFileSync(new URL(relativePath, import.meta.url), "utf8");

function nativeHighlightWindow(userAgent: string): SearchHighlightWindow {
  class MockHighlight {}
  return {
    CSS: { highlights: { set: () => {}, delete: () => {} } },
    Highlight: MockHighlight,
    navigator: { userAgent },
  };
}

describe("search highlight engine selection", () => {
  test("detects WebKit engines across macOS WKWebView, Safari, iOS WebKit and Linux WebKitGTK", () => {
    expect(
      isWebKitUserAgent(
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)"
      )
    ).toBe(true);
    expect(
      isWebKitUserAgent(
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.3 Safari/605.1.15"
      )
    ).toBe(true);
    expect(
      isWebKitUserAgent("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko)")
    ).toBe(true);
    expect(
      isWebKitUserAgent(
        "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/131.0.0.0 Mobile/15E148 Safari/604.1"
      )
    ).toBe(true);
  });

  test("keeps Chromium/WebView2, Android WebView and Firefox on native CSS.highlights", () => {
    const nonWebKitAgents = [
      "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0",
      "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
      "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chromium/131.0.0.0 Safari/537.36",
      "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/131.0.6778.135 Mobile Safari/537.36",
      "Mozilla/5.0 (Macintosh; Intel Mac OS X 10.15; rv:140.0) Gecko/20100101 Firefox/140.0",
    ];
    for (const ua of nonWebKitAgents) {
      expect(isWebKitUserAgent(ua)).toBe(false);
      expect(supportsNativeSearchHighlights(nativeHighlightWindow(ua))).toBe(true);
    }
  });

  test("falls back to measured-range overlay on WebKit and on WebViews missing CSS.highlights", () => {
    expect(
      supportsNativeSearchHighlights(
        nativeHighlightWindow(
          "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)"
        )
      )
    ).toBe(false);
    expect(
      supportsNativeSearchHighlights(
        nativeHighlightWindow(
          "Mozilla/5.0 (X11; Ubuntu; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Safari/605.1.15"
        )
      )
    ).toBe(false);
    expect(
      supportsNativeSearchHighlights({
        navigator: {
          userAgent:
            "Mozilla/5.0 (Linux; Android 10) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/80.0.3987.99 Mobile Safari/537.36",
        },
      })
    ).toBe(false);
  });

  test("both settings and configuration search hooks gate CSS.highlights via supportsNativeSearchHighlights", () => {
    const settingsHook = readRepoFile("../../src/shared/useSettingsSearchHighlight.ts");
    const configHook = readRepoFile("../../src/shared/useConfigurationSearchHighlight.ts");
    expect(settingsHook).toContain("supportsNativeSearchHighlights(view)");
    expect(configHook).toContain("supportsNativeSearchHighlights(view)");
  });
});

describe("settings search spotlight granularity", () => {
  test("resolves the nearest matching spotlight container or falls back to the element itself", () => {
    type MockNode = { id: string; closest: (selector: string) => MockNode | null };
    const block: MockNode = { id: "opacity-block", closest: () => null };
    const label: MockNode = {
      id: "opacity-label",
      closest: (selector) => (selector.includes(".settings-block") ? block : null),
    };
    const orphan: MockNode = { id: "orphan", closest: () => null };

    expect(resolveSearchSpotlightTarget(label, SETTINGS_SEARCH_SPOTLIGHT_SELECTOR)).toBe(block);
    expect(resolveSearchSpotlightTarget(orphan, SETTINGS_SEARCH_SPOTLIGHT_SELECTOR)).toBe(orphan);
    expect(
      resolveSearchSpotlightTarget<MockNode>(null, SETTINGS_SEARCH_SPOTLIGHT_SELECTOR)
    ).toBeNull();
  });

  test("spotlight selectors cover Mirror CDK rows, SHA results toggle, and configuration items", () => {
    expect(SETTINGS_SEARCH_SPOTLIGHT_SELECTOR).toContain(".settings-update-form > div");
    expect(SETTINGS_SEARCH_SPOTLIGHT_SELECTOR).toContain(".sha-diagnostics-results-toggle");
    expect(CONFIGURATION_SEARCH_SPOTLIGHT_SELECTOR).toContain(".settings-block");
    expect(CONFIGURATION_SEARCH_SPOTLIGHT_SELECTOR).toContain(".shop-goods-item");
  });

  test("background image controls and opacity slider occupy separate settings-block containers", () => {
    for (const path of [
      "../../src/pages/SettingsPage.tsx",
      "../../src/android/pages/SettingsPage.tsx",
    ]) {
      const source = readRepoFile(path);
      expect(source).toContain('<div className="settings-block settings-background-controls">');
      expect(source).toContain('<div className="settings-block settings-opacity">');
      expect(source).not.toMatch(
        /<div className="settings-block">\s*<div className="settings-background-controls">/
      );
    }
  });

  test("system logs and launch logs occupy separate settings-block containers", () => {
    const systemLogs = readRepoFile("../../src/components/SystemLogSettings.tsx");
    const blockMatches = systemLogs.match(/className="settings-block"/g) ?? [];
    expect(blockMatches.length).toBeGreaterThanOrEqual(2);

    for (const path of [
      "../../src/pages/SettingsPage.tsx",
      "../../src/android/pages/SettingsPage.tsx",
    ]) {
      const source = readRepoFile(path);
      expect(source).not.toMatch(/<div className="settings-block">\s*<SystemLogSettings \/>/);
      expect(source).toContain("<SystemLogSettings />");
    }
  });

  test("highlight stylesheets define both light and dark rules for native and overlay highlights", () => {
    const settingsCss = readRepoFile("../../src/shared/settings-search.css");
    const configActiveCss = readRepoFile("../../src/shared/configuration-search.css");
    const configPageCss = readRepoFile("../../src/pages/configuration-page.css");

    expect(settingsCss).toContain(".dark ::highlight(baas-settings-search)");
    expect(settingsCss).toContain(".dark ::highlight(baas-settings-search-active)");
    expect(settingsCss).toContain(".dark .settings-search-overlays > span");
    expect(settingsCss).toContain(".dark .settings-search-overlays > span.settings-search-active");
    expect(configActiveCss).toContain(".dark ::highlight(baas-configuration-search-active)");
    expect(configPageCss).toContain(".dark ::highlight(baas-configuration-search)");
  });
});

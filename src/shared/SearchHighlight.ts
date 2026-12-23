export interface SearchHighlightWindow {
  CSS?: {
    highlights?: { set(name: string, highlight: unknown): void; delete(name: string): void };
  };
  Highlight?: new (...ranges: Range[]) => unknown;
  navigator?: Pick<Navigator, "userAgent">;
}

export const SETTINGS_SEARCH_SPOTLIGHT_SELECTOR =
  ".settings-row, .settings-block, .settings-update-form > div, .settings-version-fields > div, .settings-version-footer, .sha-diagnostics-toolbar, .sha-diagnostics-results-toggle, tr, .settings-group-title, .settings-page-title";

export const CONFIGURATION_SEARCH_SPOTLIGHT_SELECTOR =
  ".settings-row, .settings-block, .stage-plan-section, .sweep-plan-row, .shop-goods-item, tr, .settings-group-title, .configuration-detail-heading";

/**
 * Matches WebKit engines (macOS WKWebView, Safari, iOS WebKit, Linux WebKitGTK)
 * while excluding Chromium/WebView2/Chrome/Android WebView and Firefox.
 */
export function isWebKitUserAgent(userAgent: string): boolean {
  return (
    /AppleWebKit\//i.test(userAgent) &&
    !/(?:Chrome|Chromium)\//i.test(userAgent) &&
    !/\bAndroid\b/i.test(userAgent)
  );
}

/**
 * WebKit exposes CSS.highlights, but skips ::highlight() painting on user-select:none
 * subtrees (WebKit bug 278455) and direct <button> text, and corrupts subsequent
 * ranges when non-selectable and selectable ranges share a Highlight. Because the
 * desktop shell sets global user-select:none, WebKit uses the non-mutating measured
 * range overlay instead of CSS.highlights.
 */
export function supportsNativeSearchHighlights(view: SearchHighlightWindow): boolean {
  if (!view.CSS?.highlights || !view.Highlight) return false;
  return !isWebKitUserAgent(view.navigator?.userAgent ?? "");
}

export function resolveSearchSpotlightTarget<T extends { closest(selector: string): T | null }>(
  element: T | null,
  selector: string
): T | null {
  return element?.closest(selector) ?? element;
}

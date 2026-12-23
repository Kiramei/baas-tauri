import { usesMacNativeMenu } from "@/platform/macos/NativeMenu";

/**
 * macOS desktop WebViews expose a native context menu whose AppKit paste action
 * works without WKWebView's clipboard permission popover.
 */
export function shouldUseCustomContextMenu(
  tauri: boolean,
  android: boolean,
  platform: string
): boolean {
  return !android && !usesMacNativeMenu(tauri, android, platform);
}

export function contextMenuShortcutLabels(platform: string): { copy: string; paste: string } {
  const primary = /Mac|iPhone|iPad/.test(platform) ? "Cmd" : "Ctrl";
  return { copy: `${primary}+C`, paste: `${primary}+V` };
}

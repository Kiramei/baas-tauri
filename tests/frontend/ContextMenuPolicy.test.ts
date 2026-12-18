import { expect, test } from "bun:test";
import {
  contextMenuShortcutLabels,
  shouldUseCustomContextMenu,
} from "../../src/shared/ContextMenuPolicy";

test("macOS desktop yields to the native WKWebView context menu while other desktops and WebUI keep custom menus", () => {
  expect(shouldUseCustomContextMenu(true, false, "MacIntel")).toBe(false);
  expect(shouldUseCustomContextMenu(true, false, "MacARM64")).toBe(false);
  expect(shouldUseCustomContextMenu(true, true, "Linux armv8l")).toBe(false);

  expect(shouldUseCustomContextMenu(true, false, "Win32")).toBe(true);
  expect(shouldUseCustomContextMenu(true, false, "Linux x86_64")).toBe(true);
  expect(shouldUseCustomContextMenu(false, false, "MacIntel")).toBe(true);
  expect(shouldUseCustomContextMenu(false, false, "Win32")).toBe(true);
});

test("context menu shortcut labels use Cmd on macOS and Ctrl elsewhere", () => {
  expect(contextMenuShortcutLabels("MacIntel")).toEqual({ copy: "Cmd+C", paste: "Cmd+V" });
  expect(contextMenuShortcutLabels("Win32")).toEqual({ copy: "Ctrl+C", paste: "Ctrl+V" });
  expect(contextMenuShortcutLabels("Linux x86_64")).toEqual({ copy: "Ctrl+C", paste: "Ctrl+V" });
  expect(contextMenuShortcutLabels("")).toEqual({ copy: "Ctrl+C", paste: "Ctrl+V" });
});

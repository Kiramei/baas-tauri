import { expect, test } from "bun:test";
import { scriptMethodOptions } from "../../src/shared/ScriptMethods";

test("Docker offers device methods and preserves an imported host-only value as disabled", () => {
  const methods = [
    "adb",
    "nemu",
    "scrcpy",
    "uiautomator2",
    "mss",
    "pyautogui",
    "android_local",
    "adb",
    null,
  ];
  expect(scriptMethodOptions(methods, "mss", true)).toEqual([
    { value: "adb", disabled: false },
    { value: "scrcpy", disabled: false },
    { value: "uiautomator2", disabled: false },
    { value: "mss", disabled: true },
  ]);
  expect(scriptMethodOptions(methods, "adb", false).map(({ value }) => value)).toEqual([
    "adb",
    "nemu",
    "scrcpy",
    "uiautomator2",
    "mss",
    "pyautogui",
    "android_local",
  ]);
  expect(scriptMethodOptions(undefined, "custom", true)).toEqual([
    { value: "custom", disabled: false },
  ]);
});

test("non-Windows desktop hides Windows-only methods while preserving an imported selection as disabled", () => {
  const methods = ["adb", "nemu", "scrcpy", "uiautomator2", "mss", "pyautogui", "android_local"];
  expect(scriptMethodOptions(methods, "adb", false, false)).toEqual([
    { value: "adb", disabled: false },
    { value: "scrcpy", disabled: false },
    { value: "uiautomator2", disabled: false },
  ]);
  expect(scriptMethodOptions(methods, "nemu", false, false)).toEqual([
    { value: "adb", disabled: false },
    { value: "scrcpy", disabled: false },
    { value: "uiautomator2", disabled: false },
    { value: "nemu", disabled: true },
  ]);
  expect(scriptMethodOptions(methods, "nemu", false, true).map(({ value }) => value)).toEqual(
    methods
  );
});

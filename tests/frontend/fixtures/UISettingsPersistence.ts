import assert from "node:assert/strict";
import { toast } from "sonner";

Object.assign(globalThis, { __WITH_TAURI__: false, __WITH_ANDROID__: false });
const values = new Map<string, string>();
let rejectWrites = false;
Object.defineProperty(globalThis, "localStorage", {
  configurable: true,
  value: {
    getItem: (key: string) => values.get(key) ?? null,
    removeItem: (key: string) => values.delete(key),
    setItem: (key: string, value: string) => {
      if (rejectWrites) throw new DOMException("Site storage is full", "QuotaExceededError");
      values.set(key, value);
    },
  },
});
const { createUISettingsStore } = await import("../../../src/context/UISettingsProvider");
for (const windowAcrylic of [undefined, null, 0, 1, "", "false", [], {}, true, false]) {
  const saved = JSON.stringify({ windowAcrylic, zoomScale: 100, themeColor: "#112233" });
  values.set("uiSettings", saved);
  assert.equal(createUISettingsStore().getSnapshot().windowAcrylic, windowAcrylic !== false);
  assert.equal(values.get("uiSettings"), saved);
}
for (const zoomScale of [0, null, -10]) {
  values.set("uiSettings", JSON.stringify({ zoomScale, theme: "dark" }));
  const repaired = createUISettingsStore();
  assert.equal(repaired.getSnapshot().zoomScale, 100);
  assert.equal(JSON.parse(values.get("uiSettings")!).zoomScale, 100);
  assert.equal(repaired.getSnapshot().theme, "dark");
}
const store = createUISettingsStore();
assert.equal(store.getSnapshot().windowAcrylic, true);
store.set((settings) => ({ ...settings, windowAcrylic: false }));
assert.equal(createUISettingsStore().getSnapshot().windowAcrylic, false);
store.set((settings) => ({ ...settings, zoomScale: 125 }));
store.set((settings) => ({ ...settings, zoomScale: Number("") }));
assert.equal(store.getSnapshot().zoomScale, 125);
assert.equal(JSON.parse(values.get("uiSettings")!).zoomScale, 125);
let notifications = 0;
store.subscribe(() => {
  notifications += 1;
});
store.set((settings) => ({ ...settings, lang: "zh", theme: "dark", zoomScale: 125 }));
const saved = values.get("uiSettings");
const previous = store.getSnapshot();
const previousToasts = toast.getHistory().length;

rejectWrites = true;
store.set((settings) => ({ ...settings, backgroundImageBase64: "data:image/png;base64,large" }));
assert.equal(store.getSnapshot(), previous, "a rejected image must leave the UI snapshot intact");
assert.equal(
  values.get("uiSettings"),
  saved,
  "a rejected image must not replace saved preferences"
);
assert.equal(notifications, 1, "a rejected write must not publish a misleading change");
assert.equal(toast.getHistory().length, previousToasts + 1, "storage failure must be visible");

rejectWrites = false;
store.set((settings) => ({ ...settings, assetsDisplay: false }));
assert.equal(notifications, 2);
const recovered = JSON.parse(values.get("uiSettings")!);
assert.equal(recovered.lang, "zh");
assert.equal(recovered.theme, "dark");
assert.equal(recovered.zoomScale, 125);
assert.equal(recovered.backgroundImageBase64, null);
assert.equal(recovered.assetsDisplay, false);

const { isLegacyPackFile, useLegacyPack } = await import("../../../src/shared/useLegacyAppearance");
const {
  PACK_FILENAME,
  LEGACY_APPEARANCE_ID,
  patchLegacyAppearance,
  effectiveThemeColor,
  changeThemeColor,
  BA_BLUE,
} = await import("../../../src/shared/LegacyAppearance");
const pack = useLegacyPack.getState;
const file = Bun.file(`docs/public/plugins/${PACK_FILENAME}`);
const localPack = new File([await file.arrayBuffer()], PACK_FILENAME);
assert(await isLegacyPackFile(new File([localPack], "renamed.zip")));
assert(!(await isLegacyPackFile(new File([new Uint8Array(localPack.size)], "automation.zip"))));
await pack().restore();
assert.equal(pack().assets, null);
assert.equal(store.getSnapshot().legacyAppearance, undefined);
rejectWrites = true;
await pack().install(localPack);
assert.equal(pack().failed, true);
assert.equal(pack().assets, null);
assert(!values.has(LEGACY_APPEARANCE_ID));
rejectWrites = false;
await pack().install(localPack);
assert(pack().assets?.banner);
assert(values.has(LEGACY_APPEARANCE_ID));
assert.equal(store.getSnapshot().legacyAppearance, undefined, "installing must not opt in");
store.set((state) => patchLegacyAppearance({ ...state, themeColor: "#123abc" }, { enabled: true }));
const prefs = createUISettingsStore().getSnapshot();
assert.equal(effectiveThemeColor(prefs, false), "#123abc");
assert.equal(effectiveThemeColor(prefs, true), BA_BLUE);
assert.equal(effectiveThemeColor(changeThemeColor(prefs, "#456def", true), true), "#456def");
assert.equal(
  effectiveThemeColor(patchLegacyAppearance(prefs, { enabled: false }), true),
  "#123abc"
);
useLegacyPack.setState({ assets: null });
await pack().restore();
assert(pack().assets?.banner, "a verified pack must survive reload");
useLegacyPack.setState({ assets: null });
values.set(LEGACY_APPEARANCE_ID, JSON.stringify("corrupt"));
await pack().restore();
assert.equal(pack().assets, null);
assert(pack().damaged);
assert(await pack().uninstall());
assert(!values.has(LEGACY_APPEARANCE_ID));
assert(!pack().damaged);
assert(!values.get("uiSettings")!.includes("data:image"));
console.log("Browser UI settings persistence regression passed");

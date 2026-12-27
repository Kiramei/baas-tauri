import { create } from "zustand";
import { useUISetting } from "@/context/UISettingsProvider";
import { DOCUMENTATION_URL } from "./Documentation";
import StorageUtil from "./StorageManager";
import { LEGACY_APPEARANCE_ID, PACK_FILENAME, PACK_SIZE } from "./LegacyAppearance";
import type { LegacyAssets } from "./LegacyAppearancePack";

/** Keep renamed client packs out of the backend ZIP installer. */
export async function isLegacyPackFile(file: File) {
  if (file.name.toLowerCase().startsWith("baas-legacy-ui-")) return true;
  if (file.size !== PACK_SIZE) return false;
  const { matchesLegacyPack } = await import("./LegacyAppearancePack");
  return matchesLegacyPack(new Uint8Array(await file.arrayBuffer()));
}

interface LegacyPackState {
  assets: LegacyAssets | null;
  busy: boolean;
  damaged: boolean;
  failed: boolean;
  restore: () => Promise<void>;
  install: (file?: File) => Promise<void>;
  uninstall: () => Promise<boolean>;
}

// Store the verified archive separately from editable UI preferences and profile exports.
export const useLegacyPack = create<LegacyPackState>((set, get) => ({
  assets: null,
  busy: false,
  damaged: false,
  failed: false,
  async restore() {
    if (get().assets || get().busy) return;
    const saved = StorageUtil.get(LEGACY_APPEARANCE_ID);
    if (!saved) return;
    set({ busy: true });
    try {
      const { readStoredPack } = await import("./LegacyAppearancePack");
      const assets = await readStoredPack(saved);
      set({ assets, failed: false, damaged: false });
    } catch {
      // Leave damaged data available for explicit replacement or removal. Never auto-download.
      set({ failed: true, damaged: true });
    } finally {
      set({ busy: false });
    }
  },
  async install(file) {
    if (get().busy || get().assets) return;
    set({ busy: true, failed: false });
    try {
      const { prepareLegacyPack, downloadLegacyPack } = await import("./LegacyAppearancePack");
      if (file && file.size !== PACK_SIZE) throw new Error("Invalid appearance pack size");
      const url = import.meta.env.DEV
        ? `/docs/public/plugins/${PACK_FILENAME}`
        : `${DOCUMENTATION_URL.replace(/\/$/, "")}/plugins/${PACK_FILENAME}`;
      const bytes = file ? new Uint8Array(await file.arrayBuffer()) : await downloadLegacyPack(url);
      const { assets, archive } = await prepareLegacyPack(bytes);
      await StorageUtil.setDurable(LEGACY_APPEARANCE_ID, archive);
      set({ assets, damaged: false });
    } catch {
      set({ failed: true });
    } finally {
      set({ busy: false });
    }
  },
  async uninstall() {
    if (get().busy) return false;
    set({ busy: true });
    try {
      await StorageUtil.removeDurable(LEGACY_APPEARANCE_ID);
      set({ assets: null, failed: false, damaged: false });
      return true;
    } catch {
      set({ failed: true });
      return false;
    } finally {
      set({ busy: false });
    }
  },
}));

export function useLegacyAppearance() {
  const assets = useLegacyPack((state) => state.assets);
  const appearance = useUISetting((settings) => settings.legacyAppearance);
  return assets && appearance?.enabled ? { ...appearance, assets } : null;
}

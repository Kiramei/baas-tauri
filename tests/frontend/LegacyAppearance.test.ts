import { describe, expect, test } from "bun:test";
import { existsSync, readFileSync } from "node:fs";
import { getConfigurationSections } from "../../src/shared/ConfigurationSections";
import { PACK_FILENAME, readLegacyAppearance } from "../../src/shared/LegacyAppearance";
import { openLegacyPack } from "../../src/shared/LegacyAppearancePack";

const bytes = readFileSync(new URL(`../../docs/public/plugins/${PACK_FILENAME}`, import.meta.url));

describe("optional BA appearance", () => {
  test("the standalone archive covers every platform and stays outside client public assets", async () => {
    const images = await openLegacyPack(bytes);
    expect(images.banner).toStartWith("data:image/webp;base64,");
    for (const platform of ["desktop", "webui", "android"] as const) {
      for (const section of getConfigurationSections(platform))
        expect(images[section.id]).toStartWith("data:image/webp;base64,");
    }
    expect(Object.keys(images).filter((name) => name.includes("_icon_"))).toHaveLength(8);
    for (const name of Object.keys(images)) {
      expect(
        existsSync(new URL(`../../public/icons/property/${name}.webp`, import.meta.url))
      ).toBeFalse();
    }
    expect(
      existsSync(new URL(`../../public/plugins/${PACK_FILENAME}`, import.meta.url))
    ).toBeFalse();
  });

  test("rejects both truncated and same-length modified data before unpacking", async () => {
    await expect(openLegacyPack(bytes.subarray(1))).rejects.toThrow("size");
    const altered = new Uint8Array(bytes);
    altered[altered.length - 1] ^= 1;
    await expect(openLegacyPack(altered)).rejects.toThrow("digest");
  });

  test("missing settings stay off and remote images never become banner requests", () => {
    expect(readLegacyAppearance().enabled).toBeFalse();
    const prefs = readLegacyAppearance({
      bannerImage: "https://example.org/bg.png",
      bannerWidth: -1,
    });
    expect(prefs.bannerImage).toBeNull();
    expect(prefs.bannerWidth).toBe(100);
  });
});

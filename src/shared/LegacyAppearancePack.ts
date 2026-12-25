import { unzipSync } from "fflate";
import sodium from "libsodium-wrappers-sumo";
import { LEGACY_APPEARANCE_ID, PACK_SIZE, PACK_VERSION } from "./LegacyAppearance";

const PACK_SHA256 = "4402523b814728ac78343ca1484b639aafa891e6fb36c9246de5a4e169ef3049";

export type LegacyAssets = Readonly<Record<string, string>>;

export async function readStoredPack(saved: unknown) {
  if (typeof saved !== "string" || saved.length !== 4 * Math.ceil(PACK_SIZE / 3))
    throw new Error("Invalid cached appearance pack");
  await sodium.ready;
  return openLegacyPack(sodium.from_base64(saved, sodium.base64_variants.ORIGINAL));
}

export async function matchesLegacyPack(bytes: Uint8Array) {
  if (bytes.length !== PACK_SIZE) return false;
  await sodium.ready;
  return sodium.to_hex(sodium.crypto_hash_sha256(bytes)) === PACK_SHA256;
}

/** Authenticate the exact data archive before parsing any ZIP metadata or allocating entries. */
export async function openLegacyPack(bytes: Uint8Array) {
  if (!(await matchesLegacyPack(bytes))) throw new Error("Invalid appearance pack size or digest");
  const files = unzipSync(bytes);
  const manifest = JSON.parse(new TextDecoder().decode(files["manifest.json"]));
  if (manifest.id !== LEGACY_APPEARANCE_ID || manifest.version !== PACK_VERSION)
    throw new Error("Incompatible appearance pack");
  const assets: Record<string, string> = {};
  for (const [name, image] of Object.entries(files)) {
    if (!name.endsWith(".webp")) continue;
    assets[name.slice(0, -5)] =
      `data:image/webp;base64,${sodium.to_base64(image, sodium.base64_variants.ORIGINAL)}`;
  }
  return assets as LegacyAssets;
}

export async function prepareLegacyPack(bytes: Uint8Array) {
  const assets = await openLegacyPack(bytes);
  return { assets, archive: sodium.to_base64(bytes, sodium.base64_variants.ORIGINAL) };
}

/** Bound the response even when the host omits Content-Length. */
export async function downloadLegacyPack(url: string): Promise<Uint8Array> {
  const controller = new AbortController();
  const timeout = setTimeout(() => controller.abort(), 30_000);
  try {
    const response = await fetch(url, {
      signal: controller.signal,
      credentials: "omit",
      referrerPolicy: "no-referrer",
      cache: "no-store",
    });
    if (!response.ok || !response.body) throw new Error("Appearance pack unavailable");
    const reader = response.body.getReader();
    const bytes = new Uint8Array(PACK_SIZE);
    let offset = 0;
    for (;;) {
      const { done, value } = await reader.read();
      if (done) return bytes.subarray(0, offset);
      if (offset + value.length > bytes.length) throw new Error("Oversized appearance pack");
      bytes.set(value, offset);
      offset += value.length;
    }
  } finally {
    clearTimeout(timeout);
    controller.abort();
  }
}

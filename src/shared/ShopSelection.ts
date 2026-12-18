import type { DynamicConfig } from "../types/dynamic";
import type { StaticConfig } from "../types/static";
import { serverMap } from "./GlobalUtilities";

export type ShopGood = [string, number, string?];
export const shopDefinitions = {
  common: {
    listKey: "CommonShopList",
    catalogKey: "CommonShopCatalog",
    refreshKey: "CommonShopRefreshTime",
    priceKey: "common_shop_price_list",
  },
  tactical: {
    listKey: "TacticalChallengeShopList",
    catalogKey: "TacticalChallengeShopCatalog",
    refreshKey: "TacticalChallengeShopRefreshTime",
    priceKey: "tactical_challenge_shop_price_list",
  },
} as const;

export type ShopKind = keyof typeof shopDefinitions;
export const shopKinds = Object.keys(shopDefinitions) as ShopKind[];

function validCatalog(value: unknown): value is ShopGood[] {
  return (
    Array.isArray(value) &&
    value.every(
      (row) =>
        Array.isArray(row) &&
        typeof row[0] === "string" &&
        Number.isFinite(row[1]) &&
        (row.length === 2 || (row.length === 3 && typeof row[2] === "string"))
    )
  );
}

export function getShopState(
  kind: ShopKind,
  settings: Partial<DynamicConfig>,
  prices: Partial<StaticConfig>
) {
  const definition = shopDefinitions[kind];
  const current = prices[definition.priceKey]?.[serverMap[settings.server ?? ""]];
  const goods: ShopGood[] = validCatalog(current) ? current : [];
  const catalog = settings[definition.catalogKey];
  const snapshot: ShopGood[] = validCatalog(catalog) ? catalog : [];
  const list = settings[definition.listKey];
  const selection = Array.isArray(list) ? list : [];
  const invalid = selection.some((value) => value !== 0 && value !== 1);
  const mismatch = selection.length !== goods.length;
  let mode: "none" | "legacy-manual" | "auto-diff" = "none";
  if (goods.length && selection.some((value) => value !== 0)) {
    if (invalid || (catalog?.length && !snapshot.length) || (!snapshot.length && mismatch))
      mode = "legacy-manual";
    else if (snapshot.length && (mismatch || JSON.stringify(snapshot) !== JSON.stringify(goods)))
      mode = "auto-diff";
  }
  return { ...definition, kind, selection, goods, snapshot, mode };
}

export type ShopState = ReturnType<typeof getShopState>;

export function toggleShopSlot(
  selection: readonly number[],
  index: number,
  length: number
): number[] {
  const next = Array.from({ length }, (_, i) => Number(selection[i] === 1));
  if (Number.isSafeInteger(index) && index >= 0 && index < length) next[index] = 1 - next[index];
  return next;
}

/** The two fields must travel in the same Sync patch, including catalog-only changes. */
export function shopSelectionPatch(shop: ShopState, selection: readonly number[]) {
  return {
    [shop.listKey]: shop.goods.map((_, index) => Number(selection[index] === 1)),
    [shop.catalogKey]: shop.goods,
  };
}

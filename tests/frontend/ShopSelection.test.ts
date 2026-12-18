import { describe, expect, test } from "bun:test";
import { diffShopCatalog } from "../../src/shared/ShopCatalogDiff";
import {
  getShopState,
  shopSelectionPatch,
  toggleShopSlot,
  type ShopGood,
} from "../../src/shared/ShopSelection";

const old: [string, number][] = [
  ["A", 50],
  ["B", 50],
  ["C", 50],
  ["D", 50],
  ["E", 50],
  ["F", 50],
  ["30AP", 15],
  ["60AP", 30],
  ["Book", 5],
  ["Credits", 4],
  ["Credits", 20],
];
const current: [string, number][] = [
  old[6],
  old[7],
  ["New", 50],
  ...old.slice(0, 6),
  ...old.slice(8),
];
const prices = { tactical_challenge_shop_price_list: { CN: old, Global: current } };
const selected = old.map((_, index) => Number(index === 6 || index === 7));
const profile = { server: "国际服", TacticalChallengeShopList: selected };

describe("shop purchase snapshots", () => {
  test("only writes a dense, bounded binary list, even on the first click", () => {
    const original = [1, 0];
    expect(toggleShopSlot(original, 1, 5)).toEqual([1, 1, 0, 0, 0]);
    expect(toggleShopSlot([1, 0, 1, 1], 2, 3)).toEqual([1, 0, 0]);
    expect(toggleShopSlot([1, 5], 9, 3)).toEqual([1, 0, 0]);
    expect(original).toEqual([1, 0]);
  });

  test("ignores empty, unloaded or compatible profiles and never guesses an old layout", () => {
    expect(getShopState("tactical", profile, {}).mode).toBe("none");
    expect(getShopState("tactical", { ...profile, server: "官服" }, prices).mode).toBe("none");
    expect(
      getShopState("tactical", { ...profile, TacticalChallengeShopList: [0] }, prices).mode
    ).toBe("none");
    expect(getShopState("tactical", profile, prices).mode).toBe("legacy-manual");
    expect(
      getShopState("tactical", { ...profile, TacticalChallengeShopList: [null] as never }, prices)
        .mode
    ).toBe("legacy-manual");
  });

  test("moves both AP offers, shifts other goods and defaults the addition to off", () => {
    const shop = getShopState(
      "tactical",
      { ...profile, TacticalChallengeShopCatalog: old },
      prices
    );
    expect(shop.mode).toBe("auto-diff");
    const { changes, suggested, requiresConfirmation } = diffShopCatalog(old, current, selected);
    expect(changes.map((row) => row.kind)).toEqual([
      "moved",
      "moved",
      "inserted",
      ...Array(9).fill("shifted"),
    ]);
    expect(changes.slice(0, 3).map((row) => row.oldIndex)).toEqual([6, 7, null]);
    expect(suggested).toEqual([1, 1, ...Array(10).fill(0)]);
    expect(requiresConfirmation).toBe(false);
    const patch = shopSelectionPatch(shop, toggleShopSlot(suggested, 2, current.length));
    expect(patch).toEqual({
      TacticalChallengeShopList: [1, 1, 1, ...Array(9).fill(0)],
      TacticalChallengeShopCatalog: current,
    });
    expect(getShopState("tactical", { ...profile, ...patch }, prices).mode).toBe("none");
  });

  test("detects same-length reorders and distinguishes identically named offers by price", () => {
    const swapped = [...old.slice(0, -2), old[10], old[9]];
    const shop = getShopState(
      "tactical",
      { ...profile, server: "官服", TacticalChallengeShopCatalog: swapped },
      prices
    );
    expect(shop.mode).toBe("auto-diff");
    const { suggested } = diffShopCatalog(
      swapped,
      old,
      old.map((_, i) => Number(i === 9))
    );
    expect(suggested.slice(-2)).toEqual([0, 1]);
  });

  test("preserves each duplicate at most once, and never purchases an extra copy", () => {
    const gem: ShopGood = ["Gem", 8000, "creditpoints"];
    const base = [gem, gem, old[0], gem, gem];
    const result = diffShopCatalog(base, [old[1], ...base, gem], [0, 1, 0, 1, 0]);
    expect(result.suggested).toEqual([0, 0, 1, 0, 1, 0, 0]);
    expect(result.changes.filter((row) => row.kind === "inserted")).toHaveLength(2);
  });

  test("drops removed goods and requires review of selected price, currency or replacement changes", () => {
    const base: ShopGood[] = [
      ["A", 5],
      ["B", 5, "creditpoints"],
      ["C", 3],
      ["D", 9],
      ["E", 9],
    ];
    const next: ShopGood[] = [
      ["A", 6],
      ["B", 5, "pyroxene"],
      ["Z", 3],
      ["D", 9],
    ];
    const result = diffShopCatalog(base, next, [1, 1, 1, 1, 1]);
    expect(result.changes.map((row) => row.kind)).toEqual([
      "ambiguous",
      "ambiguous",
      "ambiguous",
      "same",
      "removed",
    ]);
    expect(result.suggested).toEqual([0, 0, 0, 1]);
    expect(result.requiresConfirmation).toBe(true);
    expect(diffShopCatalog(base, next, [0, 0, 0, 1, 1]).requiresConfirmation).toBe(false);
    expect(diffShopCatalog(base, base, [1]).requiresConfirmation).toBe(true);
  });

  test("every old and new occurrence is accounted for across mixed edits", () => {
    const lists: ShopGood[][] = [
      [],
      [old[0]],
      [old[1], old[0]],
      [old[0], old[0], old[1]],
      old,
      current,
      old.toReversed(),
    ];
    for (const before of lists)
      for (const after of lists) {
        const { changes, suggested } = diffShopCatalog(
          before,
          after,
          before.map(() => 1)
        );
        const indices = (key: "oldIndex" | "newIndex") =>
          changes.flatMap((row) => (row[key] === null ? [] : [row[key]])).sort((a, b) => a - b);
        expect(indices("oldIndex")).toEqual([...before.keys()]);
        expect(indices("newIndex")).toEqual([...after.keys()]);
        for (const { oldIndex, newIndex } of changes) {
          if (newIndex !== null && suggested[newIndex])
            expect(after[newIndex]).toEqual(before[oldIndex!]);
        }
      }
  });
});

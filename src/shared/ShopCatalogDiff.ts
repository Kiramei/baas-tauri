import type { ShopGood } from "./ShopSelection";

export type ShopChangeKind = "same" | "shifted" | "moved" | "inserted" | "removed" | "ambiguous";
export type ShopChange = {
  kind: ShopChangeKind;
  oldIndex: number | null;
  newIndex: number | null;
  wasSelected: boolean;
};

/** Stable anchors keep repeated entries in sequence, even when their indices shift. */
function anchors(before: string[], after: string[]) {
  const lengths = Array.from(
    { length: before.length + 1 },
    () => new Uint32Array(after.length + 1)
  );
  for (let i = before.length - 1; i >= 0; i--) {
    for (let j = after.length - 1; j >= 0; j--) {
      lengths[i][j] =
        before[i] === after[j]
          ? 1 + lengths[i + 1][j + 1]
          : Math.max(lengths[i + 1][j], lengths[i][j + 1]);
    }
  }
  const pairs: [number, number][] = [];
  let i = 0;
  let j = 0;
  while (i < before.length && j < after.length) {
    if (before[i] === after[j]) pairs.push([i++, j++]);
    else if (lengths[i + 1][j] > lengths[i][j + 1]) i++;
    else j++;
  }
  return pairs;
}

/** Match each occurrence at most once. Only an exact tuple may inherit a purchase. */
export function diffShopCatalog(old: ShopGood[], current: ShopGood[], selection: number[]) {
  const before = old.map((row) => JSON.stringify(row));
  const after = current.map((row) => JSON.stringify(row));
  const stable = anchors(before, after);
  const unusedOld = new Set(old.keys());
  const unusedNew = new Set(current.keys());
  const changes: ShopChange[] = [];
  const suggested = current.map(() => 0);
  function pair(kind: ShopChangeKind, oldIndex: number | null, newIndex: number | null) {
    const wasSelected = oldIndex !== null && selection[oldIndex] === 1;
    if (oldIndex !== null) unusedOld.delete(oldIndex);
    if (newIndex !== null) {
      unusedNew.delete(newIndex);
      if (wasSelected && kind !== "ambiguous") suggested[newIndex] = 1;
    }
    changes.push({ kind, oldIndex, newIndex, wasSelected });
  }

  for (const [i, j] of stable) pair(i === j ? "same" : "shifted", i, j);
  for (const j of unusedNew) {
    const key = after[j];
    const i = before.indexOf(key);
    if (
      unusedOld.has(i) &&
      before.lastIndexOf(key) === i &&
      after.indexOf(key) === j &&
      after.lastIndexOf(key) === j
    )
      pair("moved", i, j);
  }

  // A changed price or currency can also cross an anchor. Show the old offer for
  // comparison, but never treat the shared name alone as a purchase instruction.
  for (const j of unusedNew) {
    const i = old.findIndex((row, index) => unusedOld.has(index) && row[0] === current[j][0]);
    if (i >= 0) pair("ambiguous", i, j);
  }
  // Pair replacements only within the same gap. Unpaired slots are additions or removals.
  const end: [number, number] = [old.length, current.length];
  for (const [i, j] of [...stable, end]) {
    const left = [...unusedOld].filter((index) => index < i);
    const right = [...unusedNew].filter((index) => index < j);
    for (let k = 0; k < Math.max(left.length, right.length); k++) {
      if (k >= left.length) pair("inserted", null, right[k]);
      else if (k >= right.length) pair("removed", left[k], null);
      else pair("ambiguous", left[k], right[k]);
    }
  }

  changes.sort((a, b) => (a.newIndex ?? Infinity) - (b.newIndex ?? Infinity));
  return {
    changes,
    suggested,
    requiresConfirmation:
      selection.length !== old.length ||
      changes.some((row) => row.wasSelected && row.kind === "ambiguous"),
  };
}

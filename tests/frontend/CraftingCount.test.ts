import { expect, test } from "bun:test";
import { isCraftingCountValid } from "../../src/shared/CraftingCount";

test("crafting accepts integer counts through 999 for both stored values and input drafts", () => {
  for (const count of [1, "10", "11", "99", "999", 999]) {
    expect(isCraftingCountValid(count)).toBe(true);
  }
  for (const count of ["", "0", -1, "1.5", "1000", "invalid"]) {
    expect(isCraftingCountValid(count)).toBe(false);
  }
});

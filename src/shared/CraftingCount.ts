export const MIN_CRAFTING_COUNT = 1;
export const MAX_CRAFTING_COUNT = 999;

export function isCraftingCountValid(value: string | number): boolean {
  const count = Number(value);
  return Number.isInteger(count) && count >= MIN_CRAFTING_COUNT && count <= MAX_CRAFTING_COUNT;
}

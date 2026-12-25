import { expect, test } from "bun:test";
import { beforeLightweightMode, flushLightweightEdits } from "../../src/shared/LightweightMode";

test("lightweight mode waits for active editors and keeps the window on save failure", async () => {
  const saves: string[] = [];
  const removeDraft = beforeLightweightMode(() => {
    saves.push("draft");
    return true;
  });
  let finish!: (saved: boolean) => void;
  const removePlugin = beforeLightweightMode(
    () =>
      new Promise<boolean>((resolve) => {
        finish = resolve;
      })
  );
  try {
    const pending = flushLightweightEdits();
    expect(saves).toEqual(["draft"]);
    finish(false);
    expect(await pending).toBe(false);
    removePlugin();
    expect(await flushLightweightEdits()).toBe(true);
    expect(saves).toEqual(["draft", "draft"]);
  } finally {
    removePlugin();
    removeDraft();
  }
  expect(await flushLightweightEdits()).toBe(true);
  expect(saves).toHaveLength(2);
});

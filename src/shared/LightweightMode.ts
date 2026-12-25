// Editors own their debounce timers. Give them a chance to commit before WebView teardown.
type Save = () => boolean | Promise<boolean>;
const saves = new Set<Save>();

export function beforeLightweightMode(save: Save) {
  saves.add(save);
  return () => saves.delete(save);
}

export async function flushLightweightEdits() {
  const results = await Promise.all(Array.from(saves, (save) => save()));
  return results.every(Boolean);
}

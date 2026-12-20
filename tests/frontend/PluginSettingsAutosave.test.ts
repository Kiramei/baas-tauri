import { describe, expect, test } from "bun:test";
import { PluginSettingsAutosave } from "../../src/shared/PluginSettingsAutosave";
import type { PluginSettings } from "../../src/shared/Plugins";

const settings = (revision: number, values: PluginSettings["values"]): PluginSettings => ({
  config_id: "profile",
  plugin_id: "baas.auto-push",
  revision,
  values,
});

describe("autosaved plugin settings", () => {
  test("edits arriving during a write use the acknowledged revision and keep only the latest draft", async () => {
    const writes: { revision: number; values: PluginSettings["values"] }[] = [];
    const replies: ((value: PluginSettings) => void)[] = [];
    const autosave = new PluginSettingsAutosave((revision, values) => {
      writes.push({ revision, values });
      return new Promise((resolve) => replies.push(resolve));
    });
    autosave.load(settings(3, { normal_stages: "4" }));

    const first = autosave.flush({ normal_stages: "5" });
    await Promise.resolve();
    autosave.schedule({ normal_stages: "6" });
    const beforeRun = autosave.flush({ normal_stages: "7" });
    expect(writes).toEqual([{ revision: 3, values: { normal_stages: "5" } }]);
    replies[0](settings(4, { normal_stages: "5" }));
    await Promise.resolve();
    expect(writes).toEqual([
      { revision: 3, values: { normal_stages: "5" } },
      { revision: 4, values: { normal_stages: "7" } },
    ]);
    replies[1](settings(5, { normal_stages: "7" }));
    expect(await first).toBe(true);
    expect(await beforeRun).toBe(true);
    expect(autosave.getSnapshot()).toEqual({ state: "saved" });
  });

  test("an invalid replacement cancels a deferred write", async () => {
    let writes = 0;
    const autosave = new PluginSettingsAutosave(async () => {
      writes += 1;
      return settings(4, {});
    });
    autosave.load(settings(3, { story_episodes: "1" }));
    autosave.schedule({ story_episodes: "2" });
    autosave.schedule(null);
    expect(await autosave.flush()).toBe(true);
    expect(writes).toBe(0);
  });

  test("a rejected save blocks execution and keeps the last confirmed revision", async () => {
    const conflict = new Error("Settings revision changed");
    const revisions: number[] = [];
    const autosave = new PluginSettingsAutosave(async (revision) => {
      revisions.push(revision);
      throw conflict;
    });
    autosave.load(settings(3, { manual_boss: false }));
    expect(await autosave.flush({ manual_boss: true })).toBe(false);
    expect(autosave.getSnapshot()).toEqual({ state: "error", error: conflict });
    expect(await autosave.flush()).toBe(false);
    expect(revisions).toEqual([3]);
  });
});

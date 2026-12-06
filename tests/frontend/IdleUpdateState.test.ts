import { describe, expect, test } from "bun:test";
import {
  allProfilesIdle,
  captureUpdateResumeState,
  idleBackendUpdateCandidate,
  isUpdateResumeStateForRoot,
  restoreUpdateResumeState,
  performIdleUpdate,
} from "../../src/shared/IdleUpdateState";

const idle = { running: true, current_task: null, waiting_tasks: [], run_mode: "scheduler" };

describe("idle backend update", () => {
  const transaction = (calls: string[], fail?: string) =>
    Object.fromEntries(
      ["save", "stop", "update", "restore", "clear"].map((step) => [
        step,
        async () => {
          calls.push(step);
          if (step === fail) throw new Error(step);
        },
      ])
    ) as Parameters<typeof performIdleUpdate>[0];

  test("saves before stopping and keeps the snapshot through a successful update", async () => {
    const calls: string[] = [];
    await performIdleUpdate(transaction(calls));
    expect(calls).toEqual(["save", "stop", "update"]);
  });

  test("failed persistence leaves the running scripts untouched", async () => {
    const calls: string[] = [];
    await expect(performIdleUpdate(transaction(calls, "save"))).rejects.toThrow("save");
    expect(calls).toEqual(["save"]);
  });

  test("failed update restores scripts before clearing the snapshot", async () => {
    const calls: string[] = [];
    await expect(performIdleUpdate(transaction(calls, "update"))).rejects.toThrow("update");
    expect(calls).toEqual(["save", "stop", "update", "restore", "clear"]);
  });

  test("failed restore preserves the snapshot for the next startup", async () => {
    const calls: string[] = [];
    const steps = transaction(calls, "restore");
    steps.update = async () => {
      throw new Error("update");
    };
    await expect(performIdleUpdate(steps)).rejects.toThrow("restore");
    expect(calls).toEqual(["save", "stop", "restore"]);
  });

  test("running and stopped configurations can both be idle", () => {
    expect(allProfilesIdle(["a", "b"], { a: idle, b: { ...idle, running: false } })).toBe(true);
    expect(allProfilesIdle(["a"], { a: { ...idle, current_task: "cafe" } })).toBe(false);
    expect(allProfilesIdle(["a"], { a: { ...idle, waiting_tasks: ["cafe"] } })).toBe(false);
    expect(allProfilesIdle(["a"], { a: { ...idle, run_mode: "single" } })).toBe(false);
  });

  test("empty and incomplete snapshots cannot authorize an update", () => {
    expect(allProfilesIdle([], {})).toBe(false);
    expect(allProfilesIdle(["a", "b"], { a: idle })).toBe(false);
    expect(allProfilesIdle(["a"], { a: { running: false } })).toBe(false);
  });

  test("a checked version triggers only once while the installation stays at the old version", () => {
    const report = { local: "installed", remote: "checked", channel: "stable", method: "github" };
    const first = idleBackendUpdateCandidate(report, "/BAAS", null)!;
    expect(first.target).toEqual({
      mode: "checked",
      channel: "stable",
      version: "checked",
      source: "github",
    });

    const saved = JSON.parse(JSON.stringify(first.attempt));
    expect(idleBackendUpdateCandidate(report, "/BAAS", saved)).toBeNull();
    expect(idleBackendUpdateCandidate({ ...report, method: "mirrorc" }, "/BAAS", saved)).toBeNull();

    const later = idleBackendUpdateCandidate(
      { ...report, remote: "another", method: "mirrorc" },
      "/BAAS",
      saved
    )!;
    expect(later.target.source).toBe("mirrorc");
    expect(idleBackendUpdateCandidate(report, "/BAAS", later.attempt)).toBeNull();
    expect(
      idleBackendUpdateCandidate({ ...report, local: "reinstalled" }, "/BAAS", saved)
    ).not.toBe(null);
    expect(idleBackendUpdateCandidate(report, "/another-install", saved)).not.toBe(null);
  });

  test("a failed lookup cannot reuse the previously reported remote version", () => {
    const report = { local: "installed", remote: "checked", channel: "stable", method: "mirrorc" };
    expect(idleBackendUpdateCandidate({ ...report, error: "network" }, "/BAAS", null)).toBeNull();
  });

  test("restores only saved profiles and keeps stopped profiles stopped", async () => {
    const saved = captureUpdateResumeState("D:/BAAS", ["a", "b", "removed"], {
      a: idle,
      b: { ...idle, running: false },
      removed: idle,
    });
    const calls: string[] = [];
    await restoreUpdateResumeState(saved, ["a", "b", "new"], async (name, id) => {
      calls.push(`${name}:${id}`);
    });
    expect(calls).toEqual(["start_scheduler:a", "stop_scheduler:b"]);
    expect(saved.running).toEqual({ a: true, b: false, removed: true });
  });

  test("background setup only resumes a valid snapshot for this installation", () => {
    const saved = captureUpdateResumeState("D:/BAAS", ["a"], { a: idle });
    expect(isUpdateResumeStateForRoot(saved, "D:/BAAS")).toBe(true);
    expect(isUpdateResumeStateForRoot(saved, "D:/Other")).toBe(false);
    for (const value of [
      null,
      { ...saved, schema: 2 },
      { ...saved, running: {} },
      { ...saved, running: [true] },
      { ...saved, running: { a: "false" } },
    ]) {
      expect(isUpdateResumeStateForRoot(value, "D:/BAAS")).toBe(false);
    }
  });

  test("a restore command failure is propagated so the saved state can be retried", async () => {
    const saved = captureUpdateResumeState("D:/BAAS", ["a"], { a: idle });
    await expect(
      restoreUpdateResumeState(saved, ["a"], async () => {
        throw new Error("disconnected");
      })
    ).rejects.toThrow("disconnected");
    expect(saved.running.a).toBe(true);
  });
});

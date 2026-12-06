export type IdleScriptStatus = {
  running?: boolean;
  current_task?: string | null;
  waiting_tasks?: string[];
  run_mode?: string | null;
};

export type IdleBackendUpdateTarget = {
  mode: "checked";
  channel: "stable" | "dev";
  version: string;
  source: string;
};

type BackendVersionReport = {
  local?: unknown;
  remote?: unknown;
  updateAvailable?: boolean;
  channel?: unknown;
  method?: unknown;
  checking?: boolean;
  error?: unknown;
};

type IdleBackendUpdateAttempts = {
  root: string;
  channel: IdleBackendUpdateTarget["channel"];
  local: string;
  versions: string[];
};

export type UpdateResumeState = {
  schema: 1;
  root: string;
  running: Record<string, boolean>;
  update?: IdleBackendUpdateTarget;
  updateStarted?: boolean;
};

export const IDLE_UPDATE_ATTEMPT_KEY = "idleBackendUpdateAttempt";
export const IDLE_UPDATE_RESUME_KEY = "idleBackendUpdateResume";

export function isUpdateResumeStateForRoot(
  value: unknown,
  root: string
): value is UpdateResumeState {
  if (!value || typeof value !== "object") return false;
  const saved = value as Partial<UpdateResumeState>;
  if (
    saved.schema !== 1 ||
    saved.root !== root ||
    !saved.running ||
    typeof saved.running !== "object" ||
    Array.isArray(saved.running)
  )
    return false;
  const states = Object.values(saved.running);
  return (
    (states.length > 0 || isCheckedBackendUpdateTarget(saved.update)) &&
    states.every((running) => typeof running === "boolean")
  );
}

export function isCheckedBackendUpdateTarget(value: unknown): value is IdleBackendUpdateTarget {
  if (!value || typeof value !== "object") return false;
  const target = value as Partial<IdleBackendUpdateTarget>;
  return (
    target.mode === "checked" &&
    (target.channel === "stable" || target.channel === "dev") &&
    typeof target.version === "string" &&
    Boolean(target.version) &&
    typeof target.source === "string" &&
    Boolean(target.source)
  );
}

export function checkedBackendUpdate(report: BackendVersionReport) {
  const { local, remote: version, channel, method: source } = report;
  const target = { mode: "checked", version, channel, source };
  if (
    report.checking ||
    report.error ||
    report.updateAvailable === false ||
    typeof local !== "string" ||
    !local ||
    local === version ||
    !isCheckedBackendUpdateTarget(target)
  ) {
    return null;
  }
  return { target, local };
}

/** A target can trigger one automatic attempt while the same installation stays at its old SHA. */
export function idleBackendUpdateCandidate(
  report: BackendVersionReport,
  root: string,
  previous: IdleBackendUpdateAttempts | null | undefined
): { target: IdleBackendUpdateTarget; attempt: IdleBackendUpdateAttempts } | null {
  const checked = checkedBackendUpdate(report);
  if (!root || !checked) return null;
  const { target, local } = checked;
  const { channel, version } = target;

  const versions =
    previous?.root === root &&
    previous.channel === channel &&
    previous.local === local &&
    Array.isArray(previous.versions)
      ? previous.versions
      : [];
  if (versions.includes(version)) return null;

  return {
    target,
    attempt: { root, channel, local, versions: [...versions, version] },
  };
}

// An absent/partial status is not evidence that a profile is idle.
export function allProfilesIdle(ids: string[], statuses: Record<string, IdleScriptStatus>) {
  return (
    ids.length > 0 &&
    ids.every((id) => {
      const status = statuses[id];
      return (
        status &&
        typeof status.running === "boolean" &&
        status.current_task === null &&
        Array.isArray(status.waiting_tasks) &&
        status.waiting_tasks.length === 0 &&
        !(status.running && status.run_mode === "single")
      );
    })
  );
}

export function captureUpdateResumeState(
  root: string,
  ids: string[],
  statuses: Record<string, IdleScriptStatus>
): UpdateResumeState {
  return {
    schema: 1,
    root,
    running: Object.fromEntries(ids.map((id) => [id, statuses[id].running === true])),
  };
}

export async function restoreUpdateResumeState(
  saved: UpdateResumeState,
  ids: string[],
  command: (name: string, id: string) => Promise<unknown>
) {
  // Apply stopped states too, so startup defaults cannot override the snapshot.
  for (const id of ids) {
    if (Object.hasOwn(saved.running, id)) {
      await command(saved.running[id] ? "start_scheduler" : "stop_scheduler", id);
    }
  }
}

export async function performIdleUpdate(steps: {
  save: () => Promise<void>;
  stop: () => Promise<unknown>;
  update: () => Promise<void>;
  restore: () => Promise<void>;
  clear: () => Promise<void>;
}) {
  // A failed save must leave every script untouched.
  await steps.save();
  try {
    await steps.stop();
    await steps.update();
    // Keep the record until the next startup has successfully restored all profiles.
  } catch (error) {
    await steps.restore();
    await steps.clear();
    throw error;
  }
}

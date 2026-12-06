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
  mirrorc: boolean;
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
  return states.length > 0 && states.every((running) => typeof running === "boolean");
}

/** A target can trigger one automatic attempt while the same installation stays at its old SHA. */
export function idleBackendUpdateCandidate(
  report: {
    local?: unknown;
    remote?: unknown;
    updateAvailable?: boolean;
    channel?: unknown;
    method?: unknown;
    checking?: boolean;
    error?: unknown;
  },
  root: string,
  previous: IdleBackendUpdateAttempts | null | undefined
): { target: IdleBackendUpdateTarget; attempt: IdleBackendUpdateAttempts } | null {
  const { local, remote, channel, method } = report;
  if (
    !root ||
    report.checking ||
    report.error ||
    report.updateAvailable === false ||
    typeof local !== "string" ||
    !local ||
    typeof remote !== "string" ||
    !remote ||
    local === remote ||
    (channel !== "stable" && channel !== "dev") ||
    typeof method !== "string" ||
    !method
  ) {
    return null;
  }

  const versions =
    previous?.root === root &&
    previous.channel === channel &&
    previous.local === local &&
    Array.isArray(previous.versions)
      ? previous.versions
      : [];
  if (versions.includes(remote)) return null;

  return {
    target: { mode: "checked", version: remote, channel, mirrorc: method === "mirrorc" },
    attempt: { root, channel, local, versions: [...versions, remote] },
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

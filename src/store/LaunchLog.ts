import type { RawLogItem } from "@/types/app";
import { invoke } from "@/shared/TauriInvoke";

let pending = Promise.resolve();

/** Preserve send order across bursts. Diagnostic failures must not affect tasks. */
export function archiveLogs(rows: readonly RawLogItem[]) {
  if (!__WITH_TAURI__ || !rows.length) return;
  for (let start = 0; start < rows.length; start += 250) {
    const entries = rows.slice(start, start + 250).map(({ time, scope, level, message }) => ({
      time: time || new Date().toISOString(),
      scope,
      level,
      message,
    }));
    pending = pending
      .then(() => invoke<void>("launch_logs_record", { entries }))
      .catch(() => undefined);
  }
}

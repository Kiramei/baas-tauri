import type { BaasLogEntry } from "./client";

/** The provider replays its full history on reconnect. Only copy the unseen suffix. */
export function createTaskArchive(write: (rows: readonly BaasLogEntry[]) => void) {
  let count = 0;
  let last: BaasLogEntry | undefined;
  return (rows: readonly BaasLogEntry[], snapshot = false) => {
    if (snapshot) {
      const matches = (row: BaasLogEntry | undefined) =>
        last &&
        row &&
        last.time === row.time &&
        last.message === row.message &&
        last.scope === row.scope &&
        last.level === row.level;
      // A bounded server history can drop rows from the front while offline.
      let overlap = Math.min(count, rows.length);
      while (overlap && !matches(rows[overlap - 1])) overlap--;
      count = overlap;
      rows = rows.slice(overlap);
      if (!count) last = undefined;
    }
    if (!rows.length) return;
    count += rows.length;
    last = rows[rows.length - 1];
    write(rows);
  };
}

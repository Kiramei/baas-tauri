import type { LogItem } from "@/types/app";

export interface StartupLine {
  ms: number;
  text: string;
}

// Match the embedded Python log. Both sources retain millisecond precision.
export function startupOffset(ms: number) {
  return "+" + (ms / 1000).toFixed(3) + "s";
}

// Bootstrap writes stdout/stderr immediately. Provider history arrives later
// with ISO timestamps and may contain entries from a previous process.
export function androidStartupLog(file: string, startedAt: number | undefined, history: LogItem[]) {
  if (!startedAt || !Number.isFinite(startedAt)) return [];
  const startMs = Math.floor(startedAt * 1000);
  const lines: StartupLine[] = [];
  let ms = 0;
  for (const line of file.split(/\r\n?|\n/)) {
    const match = /^ *\+(\d+)\.(\d{3})s /.exec(line);
    if (match) ms = Number(match[1]) * 1000 + Number(match[2]);
    const text = line
      .slice(match?.[0].length ?? 0)
      .replace(/^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d(?:[.,]\d+)? (?=\[)/, "");
    if (text.trim()) lines.push({ ms, text });
  }
  for (const item of history.slice(-400)) {
    const offset = Date.parse(item.time) - startMs;
    if (!Number.isFinite(offset) || offset < 0) continue;
    const level = item.level.toUpperCase();
    const message = "[" + level + "] " + item.message;
    for (const text of message.split(/\r\n?|\n/)) {
      if (text.trim()) lines.push({ ms: offset, text });
    }
  }
  return lines.sort((a, b) => a.ms - b.ms).slice(-400);
}

export function copyableStartupLog(lines: StartupLine[]) {
  const width = Math.max(9, ...lines.map((line) => startupOffset(line.ms).length));
  return lines.map(({ ms, text }) => startupOffset(ms).padStart(width) + " " + text).join("\n");
}

import type { BaasLogEntry } from "@baas/client";
import { randomUUID } from "node:crypto";
import {
  closeSync,
  constants,
  lstatSync,
  mkdirSync,
  openSync,
  readSync,
  readdirSync,
  renameSync,
  unlinkSync,
  writeFileSync,
} from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { elapsedTime } from "../packages/baas-client/src/elapsedTime";
import { createRedactor } from "./redaction";
import { terminalText } from "./ui";

const MAX_BYTES = 100_000_000;
const HEADROOM = 2_000_000;
const NAME = /^baas-\d{8}-\d{6}-\d{3}-[a-f0-9]{8}\.log$/;
const redactor = createRedactor([process.env.BAAS_KEY]);
let active: { path: string; started: number } | undefined;

function launchDirectory() {
  const home = homedir();
  if (process.platform === "win32")
    return join(home, "AppData", "Local", "baasx", "logs", "launches");
  if (process.platform === "darwin") return join(home, "Library", "Logs", "baasx", "launches");
  return join(home, ".local", "state", "baasx", "logs", "launches");
}

// Only a session worker or a standalone command owns a log. Reattaching an
// interactive terminal must not rotate the log of its still-running worker.
export function startLaunchLog(version: string) {
  if (active) return;
  try {
    const dir = launchDirectory();
    mkdirSync(dir, { recursive: true, mode: 0o700 });
    const utc = new Date().toISOString().replace(/[-:Z]/g, "").replace(/[T.]/g, "-");
    const path = join(dir, `baas-${utc}-${randomUUID().slice(0, 8)}.log`);
    closeSync(openSync(path, "wx", 0o600));
    active = { path, started: performance.now() };
    writeLaunchLog("baasx", "start " + version);
    process.once("exit", (code) => writeLaunchLog("baasx", "exit " + code));
    const logs = readdirSync(dir, { withFileTypes: true })
      .filter((entry) => entry.isFile() && NAME.test(entry.name))
      .map((entry) => entry.name)
      .sort();
    for (const old of logs.slice(0, -10)) {
      try {
        unlinkSync(join(dir, old));
      } catch {
        // Another invocation may have pruned this entry first.
      }
    }
  } catch {
    // An unwritable home must not stop a command or contaminate JSON output.
  }
}

// Each process owns a distinct file. Copy only the surviving complete lines
// in bounded chunks, then atomically replace the file on the same volume.
function compact(path: string, length: number, data: Buffer) {
  const temporary = path + "." + randomUUID() + ".tmp";
  const fd = openSync(temporary, "wx", 0o600);
  try {
    try {
      const keep = MAX_BYTES - data.length - HEADROOM;
      if (length && keep > 0) {
        const source = openSync(path, "r");
        try {
          const buffer = Buffer.allocUnsafe(64 * 1024);
          let position = length - keep - 1;
          let boundary = false;
          for (;;) {
            const count = readSync(source, buffer, 0, buffer.length, position);
            if (!count) break;
            position += count;
            let bytes = buffer.subarray(0, count);
            if (!boundary) {
              const end = bytes.indexOf(10);
              if (end < 0) continue;
              bytes = bytes.subarray(end + 1);
              boundary = true;
            }
            if (bytes.length) writeFileSync(fd, bytes);
          }
        } finally {
          closeSync(source);
        }
      }
      writeFileSync(fd, data);
    } finally {
      closeSync(fd);
    }
    if (lstatSync(path).isFile()) renameSync(temporary, path);
  } finally {
    try {
      unlinkSync(temporary);
    } catch {
      // A successful rename already removed the temporary file.
    }
  }
}

function append(path: string, data: Buffer) {
  const stat = lstatSync(path);
  if (!stat.isFile()) return;
  if (stat.size + data.length <= MAX_BYTES) {
    // Do not recreate a launch aged out by other processes.
    const fd = openSync(path, constants.O_WRONLY | constants.O_APPEND);
    try {
      writeFileSync(fd, data);
    } finally {
      closeSync(fd);
    }
    return;
  }
  if (data.length > MAX_BYTES) {
    let cut = data.length - MAX_BYTES;
    const newline = data.indexOf(10, cut - 1);
    if (newline >= 0 && newline < data.length - 1) cut = newline + 1;
    while ((data[cut] & 0xc0) === 0x80) cut++;
    data = data.subarray(cut);
    // The incoming batch alone overflowed. Nothing older can survive.
    compact(path, 0, data);
    return;
  }
  compact(path, stat.size, data);
}

export function writeLaunchLog(source: string, message: string) {
  if (!active) return;
  try {
    const time = elapsedTime(performance.now() - active.started);
    const tag = redactor.text(terminalText(source)).replace(/[\r\n]/g, " ");
    const lines = redactor
      .text(terminalText(message.replace(/\r\n?/g, "\n")))
      .split("\n")
      .filter(Boolean)
      .map((line) => `${time} [${tag}] ${line}\n`)
      .join("");
    if (lines) append(active.path, Buffer.from(lines));
  } catch {
    // Diagnostics must not interrupt installation, shutdown, or task pumping.
  }
}

export function writeTaskLog(entry: BaasLogEntry) {
  writeLaunchLog(entry.scope, `[${entry.level}] ${entry.message}`);
}

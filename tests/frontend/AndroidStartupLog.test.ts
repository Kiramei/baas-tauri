import { expect, test } from "bun:test";
import { androidStartupLog, copyableStartupLog } from "../../src/android/startupLog";

const start = Date.parse("2026-12-14T02:06:43.123Z") / 1000;
const event = (offset: number, message: string) => ({
  time: new Date(start * 1000 + offset).toISOString(),
  level: "ERROR",
  message,
});

test("mixed startup streams share an ordered millisecond clock, including copied tracebacks", () => {
  const file = "  +0.003s [runtime] check\n  +0.020s 2026-12-14 02:06:43 [INFO] ready\n";
  const lines = androidStartupLog(file, start, [
    event(-5, "old"),
    event(13, "OCR\n  detail"),
    event(100048, "retry"),
  ]);
  expect(copyableStartupLog(lines)).toBe(
    [
      "  +0.003s [runtime] check",
      "  +0.013s [ERROR] OCR",
      "  +0.013s   detail",
      "  +0.020s [INFO] ready",
      "+100.048s [ERROR] retry",
    ].join("\n")
  );
});

test("a restart discards previous provider history and does not show a stale bootstrap file", () => {
  expect(androidStartupLog("stale", undefined, [event(5, "old")])).toEqual([]);
  expect(androidStartupLog("  +0.001s fresh", start + 1, [event(10, "old")])).toEqual([
    { ms: 1, text: "fresh" },
  ]);
});

test("the log tail stays bounded and retains the last error", () => {
  const history = Array.from({ length: 420 }, (_, i) => event(i, String(i)));
  const lines = androidStartupLog("", start, history);
  expect(lines).toHaveLength(400);
  expect(lines[0].ms).toBe(20);
  expect(lines[399].ms).toBe(419);
});

test("display units round trip without losing fractional seconds", () => {
  const file = ["  +0.000s", "  +0.083s", "  +1.000s", "  +1.240s", " +62.315s", "+120.000s"]
    .map((t) => t + " ready")
    .join("\n");
  const lines = androidStartupLog(file, start, []);
  expect(lines.map((line) => line.ms)).toEqual([0, 83, 1000, 1240, 62315, 120000]);
  expect(copyableStartupLog(lines)).toBe(file);
});

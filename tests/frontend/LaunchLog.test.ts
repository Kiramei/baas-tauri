import { expect, test } from "bun:test";
import { createTaskArchive } from "../../baasx/packages/baas-client/src/logHistory";
import { startupOffset, androidStartupLog, copyableStartupLog } from "../../src/android/startupLog";

test("the desktop and baasx archive replays only unseen records, even after history rolls over", () => {
  const written: string[] = [];
  const archive = createTaskArchive((rows) => written.push(...rows.map((row) => row.message)));
  const item = (message: string) => ({ scope: "global", time: message, level: "INFO", message });
  const [a, b, c, d, e] = ["a", "b", "c", "d", "e"].map(item);
  archive([a, b], true);
  archive([c]);
  archive([a, b, c], true);
  archive([b, c, d], true);
  archive([d, e], true);
  archive([e, e]);
  archive([], true);
  archive([a], true);
  expect(written).toEqual(["a", "b", "c", "d", "e", "e", "e", "a"]);
});

test("relative time keeps hours and milliseconds across day boundaries and legacy log copies", () => {
  expect(startupOffset(1240)).toBe("+00:00:01.240");
  expect(startupOffset(65008)).toBe("+00:01:05.008");
  expect(startupOffset(86_400_015)).toBe("+24:00:00.015");
  expect(startupOffset(360_000_123)).toBe("+100:00:00.123");
  const lines = androidStartupLog("  +1.240s old\n+25:01:05.008 new", 1, []);
  expect(copyableStartupLog(lines)).toBe("+00:00:01.240 old\n+25:01:05.008 new");
});

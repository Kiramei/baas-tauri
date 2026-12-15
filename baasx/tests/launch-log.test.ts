import { expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

function fixture(check: (dir: string, run: (args: string[]) => string) => void) {
  const home = mkdtempSync(join(tmpdir(), "baasx-test-log-"));
  const cwd = join(import.meta.dir, "..");
  const run = (args: string[]) => {
    const result = Bun.spawnSync([process.execPath, ...args], {
      cwd,
      env: {
        ...process.env,
        HOME: home,
        USERPROFILE: home,
        BAAS_KEY: "test-secret-value",
        BAASX_SESSION_WORKER: undefined,
        BAAS_PROFILE: undefined,
      },
      stdin: "ignore",
      stdout: "pipe",
      stderr: "pipe",
    });
    if (result.exitCode !== 0) throw new Error(result.stderr.toString());
    return result.stdout.toString().trim();
  };
  try {
    expect(run(["-e", "console.log(require('node:os').homedir())"])).toBe(home);
    const dir =
      process.platform === "win32"
        ? join(home, "AppData/Local/baasx/logs/launches")
        : process.platform === "darwin"
          ? join(home, "Library/Logs/baasx/launches")
          : join(home, ".local/state/baasx/logs/launches");
    mkdirSync(dir, { recursive: true });
    check(dir, run);
  } finally {
    rmSync(home, { recursive: true, force: true });
  }
}

test("a standalone launch prunes the eleventh log regardless of config home and preserves JSON", () => {
  fixture((dir, run) => {
    for (let i = 0; i < 10; i++) {
      writeFileSync(join(dir, `baas-20000101-000000-00${i}-12345678.log`), "prior");
    }
    writeFileSync(join(dir, "unrelated.log"), "untouched");
    const stdout = run([
      "src/index.ts",
      "--config-home",
      join(dir, "..", "profiles"),
      "--demo",
      "--yes",
      "--json",
      "run",
      "collect_reward",
    ]);
    expect(JSON.parse(stdout).accepted).toBeTrue();
    const files = readdirSync(dir).sort();
    expect(files).toHaveLength(11);
    expect(files[0]).toBe("baas-20000101-000000-001-12345678.log");
    expect(files[10]).toBe("unrelated.log");
    const body = readFileSync(join(dir, files[9]), "utf8");
    expect(body).toContain("[cli] run");
    expect(body).toContain("[config:sensei-cn] [INFO] 演示开始");
    expect(body).toContain("[baasx] exit 0");
    for (const line of body.trim().split("\n")) expect(line).toMatch(/^\+\d\d:\d\d:\d\d\.\d{3} /);
  });
}, 15000);

test("a 100 MB launch keeps its newest lines, drops the old prefix and masks secrets", () => {
  fixture((dir, run) => {
    run([
      "-e",
      `
      import * as fs from "node:fs";
      import { join } from "node:path";
      import { startLaunchLog, writeLaunchLog } from "./src/launch-log";
      const dir = ${JSON.stringify(dir)};
      startLaunchLog("test");
      startLaunchLog("second attach");
      const path = join(dir, fs.readdirSync(dir)[0]);
      fs.truncateSync(path, 99999994);
      fs.appendFileSync(path, "\\nkeep\\n");
      writeLaunchLog("backend", "新记录 test-secret-value\\n  last");
    `,
    ]);
    const files = readdirSync(dir);
    expect(files).toHaveLength(1);
    const body = readFileSync(join(dir, files[0]), "utf8");
    expect(body.startsWith("keep\n")).toBeTrue();
    expect(body.length).toBeLessThan(500);
    expect(body).toContain("[backend] 新记录 [REDACTED]");
    expect(body).not.toContain("test-secret-value");
    expect(body).toContain("[backend]   last");
  });
}, 15000);

test("the redraw limit never drops backend lines or leaks a split credential", () => {
  fixture((dir, run) => {
    const result = run([
      "-e",
      `
      import { PassThrough } from "node:stream";
      import { RuntimeManager } from "./src/runtime";
      import { startLaunchLog } from "./src/launch-log";
      startLaunchLog("test");
      const manager = new RuntimeManager({directory: "."});
      const stdout = new PassThrough(), stderr = new PassThrough();
      let visible = 0;
      manager.drainBackend({ stdout, stderr }, () => visible++);
      for (let i = 0; i < 45; i++) stdout.write("output-" + i + "\\n");
      stderr.write("test-sec");
      stderr.end("ret-value\\n");
      stdout.end();
      await new Promise((resolve) => setImmediate(resolve));
      console.log(visible);
    `,
    ]);
    expect(Number(result)).toBe(20);
    const body = readFileSync(join(dir, readdirSync(dir)[0]), "utf8");
    expect(body.match(/output-\d+/g)).toHaveLength(45);
    expect(body).toContain("[backend:launch-backend] [REDACTED]");
    expect(body).not.toContain("test-secret-value");
  });
}, 15000);

// One immutable backend checkout for Android packaging, legacy Darwin support and CI.
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const scripts = dirname(fileURLToPath(import.meta.url));
const revision = readFileSync(join(scripts, "docker/backend-runtime.rev"), "utf8").trim();
if (!/^[0-9a-f]{40}$/.test(revision)) throw new Error("Expected a full backend commit ID");
const cache = join(scripts, "..", ".cache", "backend-runtime");
export const runtimeRoot = join(cache, revision);
const paths = [
  "service/android/backend", "deploy/docker/webui", "deploy/macos/launch_shm.py",
  "service/transport/shm_macos.py", "deploy/installer/git_backend.py", "service/android/display.py",
  "tests/__init__.py", "tests/android_runtime", "tests/docker_runtime",
];

function git(cwd, ...args) {
  return execFileSync("git", ["-c", "core.autocrlf=false", ...args], {
    cwd, encoding: "utf8", stdio: ["ignore", "pipe", "inherit"],
    env: { ...process.env, GIT_TERMINAL_PROMPT: "0" },
  }).trim();
}

export function prepareRuntime() {
  if (!existsSync(runtimeRoot)) {
    mkdirSync(cache, { recursive: true });
    const temp = mkdtempSync(join(cache, "fetch-"));
    try {
      const repo = process.env.BAAS_RUNTIME_REPOSITORY || "https://github.com/Kiramei/baas-dev.git";
      git(temp, "init", "-q");
      git(temp, "remote", "add", "origin", repo);
      git(temp, "config", "remote.origin.promisor", "true");
      git(temp, "config", "remote.origin.partialclonefilter", "blob:none");
      git(temp, "fetch", "-q", "--depth=1", "--filter=blob:none", "--no-tags", "origin", revision);
      if (git(temp, "rev-parse", "FETCH_HEAD") !== revision) throw new Error("Wrong backend revision");
      const blobs = git(temp, "ls-tree", "-r", "--format=%(objectname)", revision, "--", ...paths).split(/\s+/);
      git(temp, "fetch", "-q", "--no-tags", "--depth=1", "origin", ...new Set(blobs));
      git(temp, "checkout", "-q", revision, "--", ...paths);
      try {
        renameSync(temp, runtimeRoot);
      } catch (error) {
        if (!existsSync(runtimeRoot)) throw error; // A parallel build may have populated it.
      }
    } finally {
      rmSync(temp, { recursive: true, force: true });
    }
  }
  // Never package a dirty checkout or stray files from a previous build.
  git(runtimeRoot, "diff", "--exit-code", "--quiet", revision, "--", ...paths);
  if (git(runtimeRoot, "ls-files", "--others", "--", "service/android")) {
    throw new Error("Unexpected files in the cached Android package at " + runtimeRoot);
  }
  return runtimeRoot;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const root = prepareRuntime();
  const [action, dest] = process.argv.slice(2);
  if (action === "macos") {
    for (const file of ["deploy/macos/launch_shm.py", "service/transport/shm_macos.py"]) {
      copyFileSync(join(root, file), join(dest, file.split("/").pop()));
    }
  } else if (action === "android" || action === "docker") {
    const args = action === "android" && dest === "bootstrap"
      ? ["tests.android_runtime.test_android_bootstrap_preserve"]
      : ["discover", "-s", "tests/" + action + "_runtime"];
    execFileSync(process.env.PYTHON || "python", ["-B", "-X", "utf8", "-m", "unittest", ...args], {
      cwd: root, stdio: "inherit",
    });
  } else {
    console.log(root);
  }
}

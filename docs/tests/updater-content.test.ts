import { expect, test } from "bun:test";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import audit from "../evidence/updater-source-audit.json";
import layout from "../evidence/updater-layout.json";

const read = (file: string) => readFileSync(new URL("../../" + file, import.meta.url), "utf8").replaceAll("\r\n", "\n");
const sha = (value: string) => createHash("sha256").update(value).digest("hex");

test("updater documentation pins inspected sources without claiming a runtime update", () => {
  expect(audit.verificationKind).toContain("code inspection");
  expect(audit.runtimeUpdateExecuted).toBe(false);
  expect(audit.sources).toHaveLength(22);
  expect(audit.sourceReferences).toHaveLength(66);
  expect(new Set(audit.sources.map(source => source.scope))).toEqual(new Set(["desktop", "android", "android-preview", "backend"]));
  for (const source of audit.sources) {
    expect(source.gitContentVerified).toBe(true);
    expect(source.sha256).toMatch(/^[a-f0-9]{64}$/);
    expect(source.revision).toMatch(/^[a-f0-9]{40}$/);
    expect(source.lines).toBeGreaterThan(0);
  }
  for (const reference of audit.sourceReferences) {
    const url = new URL(reference.url);
    const parts = url.pathname.split("/").filter(Boolean);
    const source = audit.sources.find(source => source.repository === parts.slice(0, 2).join("/") &&
      source.revision === parts[3] && source.file === parts.slice(4).join("/"));
    expect(source).toBeDefined();
    expect(reference.startLine).toBeGreaterThan(0);
    expect(reference.endLine).toBeGreaterThanOrEqual(reference.startLine);
    expect(reference.endLine).toBeLessThanOrEqual(source!.lines);
  }
  const mirror = audit.mirrorCredentialSupplement;
  expect(mirror.verificationKind).toContain("code inspection");
  expect(mirror.runtimeUpdateExecuted).toBe(false);
  expect(mirror.sources).toHaveLength(11);
  expect(new Set(mirror.sources.map(source => source.revision)).size).toBe(1);
  for (const source of mirror.sources) {
    expect(source.gitContentVerified).toBe(true);
    expect(source.revision).toMatch(/^[a-f0-9]{40}$/);
    expect(source.sha256).toMatch(/^[a-f0-9]{64}$/);
  }
  const integration = audit.integrationSupplement;
  expect(integration.verificationKind).toContain("code inspection");
  expect(integration.runtimeUpdateExecuted).toBe(false);
  expect(integration.sources.map(source => source.file)).toContain("crates/baas-updater/src/environ.rs");
  expect(integration.sources.map(source => source.file)).toContain("src-tauri/src/platform/windows/portable_transaction.rs");
  expect(new Set(integration.sources.map(source => source.revision)).size).toBe(1);
  for (const source of integration.sources) {
    expect(source.gitContentVerified).toBe(true);
    expect(source.revision).toMatch(/^[a-f0-9]{40}$/);
  }
  const packaging = audit.clientPackagingSupplement;
  expect(packaging.verificationKind).toContain("code inspection");
  expect(packaging.runtimeUpdateExecuted).toBe(false);
  expect(packaging.sources.some(source => source.file === "src-tauri/src/platform/linux_package.rs")).toBe(true);
  const devIntegration = audit.clientDevIntegrationSupplement;
  expect(devIntegration.verificationKind).toContain("code inspection");
  expect(devIntegration.runtimeUpdateExecuted).toBe(false);
  expect(devIntegration.sources.map(source => source.file)).toEqual(["scripts/ci/release-contract.mjs"]);
  const releasePolicy = audit.mainReleasePolicySupplement;
  expect(releasePolicy.verificationKind).toContain("code inspection");
  expect(releasePolicy.runtimeUpdateExecuted).toBe(false);
  const desktopFollowup = audit.desktopReleaseFollowupSupplement;
  expect(desktopFollowup.verificationKind).toContain("code inspection");
  expect(desktopFollowup.runtimeUpdateExecuted).toBe(false);
  const desktopStartup = audit.desktopStartupSupplement;
  const desktopSetupTransport = audit.desktopSetupTransportSupplement;
  const desktopBackendSources = audit.desktopBackendSourcesSupplement;
  expect(desktopSetupTransport.verificationKind).toContain("code inspection");
  expect(desktopSetupTransport.runtimeUpdateExecuted).toBe(false);
  const desktopUpdateRecovery = audit.desktopUpdateRecoverySupplement;
  expect(desktopUpdateRecovery.verificationKind).toContain("code inspection");
  expect(desktopUpdateRecovery.runtimeUpdateExecuted).toBe(false);
  const bridgeAndPid = audit.androidBridgeAndBackendPidSupplement;
  expect(bridgeAndPid.verificationKind).toContain("code inspection");
  expect(bridgeAndPid.runtimeUpdateExecuted).toBe(false);
  const launchLogs = audit.startupAndLaunchLogsSupplement;
  expect(launchLogs.verificationKind).toContain("code inspection");
  expect(launchLogs.runtimeUpdateExecuted).toBe(false);
  const launchFiles = launchLogs.sources.map(source => source.file);
  expect(launchFiles).toContain("src-tauri/src/launch_log.rs");
  expect(launchFiles).toContain("src-tauri/gen/android/app/src/main/python/android_backend/launch_log.py");
  expect(launchFiles).toContain("baasx/src/launch-log.ts");
  const checkedSources = [
    ...integration.sources, ...packaging.sources, ...devIntegration.sources, ...releasePolicy.sources,
    ...desktopFollowup.sources, ...audit.updateSourceFollowup.sources, ...desktopStartup.sources,
    ...desktopSetupTransport.sources, ...desktopBackendSources.sources, ...desktopUpdateRecovery.sources,
    ...bridgeAndPid.sources, ...launchLogs.sources,
  ];
  const current = new Map(checkedSources.map(source => [source.file, source]));
  const revision = read("scripts/docker/backend-runtime.rev").trim();
  const overrides = new Map(audit.runtimeMigrationSupplement.sources.map(source => [source.previousFile, source]));
  for (const key of overrides.keys()) expect(current.has(key)).toBe(true);
  const appImage = audit.linuxAppImageSupplement;
  expect(appImage.verificationKind).toContain("code inspection");
  expect(appImage.runtimeUpdateExecuted).toBe(false);
  const discovery = audit.desktopDiscoverySupplement;
  expect(discovery.verificationKind).toContain("code inspection");
  expect(discovery.runtimeUpdateExecuted).toBe(false);
  const installProtection = audit.desktopInstallProtectionSupplement;
  expect(installProtection.verificationKind).toContain("code inspection");
  expect(installProtection.runtimeUpdateExecuted).toBe(false);
  expect(new Set(installProtection.sources.map(source => source.revision)).size).toBe(1);
  const protectedFiles = installProtection.sources.map(source => source.file);
  expect(protectedFiles).toContain("crates/baas-updater/src/repo.rs");
  expect(protectedFiles).toContain("crates/baas-updater/src/workflow.rs");
  expect(protectedFiles).toContain("src-tauri/src/commands.rs");
  expect(protectedFiles).toContain("src/pages/SetupPage.tsx");
  const lightweight = audit.desktopLightweightSupplement;
  expect(lightweight.verificationKind).toContain("code inspection");
  expect(lightweight.runtimeUpdateExecuted).toBe(false);
  expect(new Set(lightweight.sources.map(source => source.revision)).size).toBe(1);
  const resumeFiles = lightweight.sources.map(source => source.file);
  expect(resumeFiles).toContain("src-tauri/src/platform/desktop.rs");
  expect(resumeFiles).toContain("src/pages/SetupPage.tsx");
  expect(resumeFiles).toContain("src/store/WebsocketStore.ts");
  const appearance = audit.appearanceSupplement;
  expect(appearance.verificationKind).toContain("code inspection");
  expect(appearance.runtimeUpdateExecuted).toBe(false);
  expect(appearance.sources.map(source => source.file)).toEqual(["src/pages/SettingsPage.tsx", "src/android/pages/SettingsPage.tsx"]);
  const followupSources = new Map([
    ...appImage.sources, ...discovery.sources, ...installProtection.sources, ...lightweight.sources, ...appearance.sources,
  ].map(source => [source.file, source]));
  for (const file of followupSources.keys()) {
    expect(current.has(file)).toBe(true);
    expect(overrides.get(file)?.repository).not.toBe("Kiramei/baas-dev");
  }
  for (const [file, original] of current) {
    const migrated = overrides.get(file);
    const source = followupSources.get(file) ?? migrated ?? original;
    expect(source.gitContentVerified).toBe(true);
    expect(source.revision).toMatch(/^[a-f0-9]{40}$/);
    if (migrated?.repository === "Kiramei/baas-dev") {
      expect(source.revision).toBe(revision);
      expect(source.file).toStartWith("service/android/backend/");
      expect(sha(read(`.cache/backend-runtime/${revision}/${source.file}`))).toBe(source.sha256);
    } else {
      expect(sha(read(source.file))).toBe(source.sha256);
    }
  }
  // Preserve the historical pinned audit; later source inspections supersede
  // only the pages they reviewed.
  for (const [file, expected] of Object.entries({
    ...audit.testedPages, ...mirror.testedPages, ...integration.testedPages, ...packaging.testedPages,
    ...releasePolicy.testedPages, ...desktopStartup.testedPages, ...desktopSetupTransport.testedPages,
    ...desktopBackendSources.testedPages, ...desktopUpdateRecovery.testedPages,
    ...audit.baasxRegistrySupplement.testedPages, ...bridgeAndPid.testedPages, ...launchLogs.testedPages,
    ...audit.runtimeMigrationSupplement.testedPages, ...audit.readmeReleaseSupplement.testedPages,
    ...appImage.testedPages, ...installProtection.testedPages, ...lightweight.testedPages, ...appearance.testedPages,
  }))
    expect(sha(read(file))).toBe(expected);
  expect(audit.historySupplement.revision).toBe("7cb82895bcb78adb82b8f185199f51ef18b57cfa");
  expect(audit.historySupplement.sources).toHaveLength(3);
  for (const source of audit.historySupplement.sources) {
    expect(source.sha256).toMatch(/^[a-f0-9]{64}$/);
    expect(integration.sources.some(current => current.file === source.file)).toBe(true);
  }
  expect(JSON.stringify(audit)).not.toMatch(/WorkSpace|\.codex_tmp|[A-Z]:\\|accessToken|accountId|pngBase64/);
});

test("both updater guides retain activation, cancellation, integrity and installer limitations", () => {
  for (const locale of ["zh", "en"]) {
    const content = read(`docs/content/docs/${locale}/reference/updater-internals.mdx`);
    for (const term of ["stopAllTasks", "UpdaterTermManager", "BackendProcessManager", "SourceSelector", "GitUpdateGuard",
      "sync_android_repository", "sync_git2_worktree", "stoppedTasks", "CertificateOk", "CertificatePassthrough",
      "MirrorLatest.sha256", "Minisign", "FileProvider", "restarted: false", "restart_deferred: true", ".baas-next"])
      expect(content).toContain(term);
    for (const term of ["backend-service-overlay", "BAAS_SERVICE_OVERLAY_ROOT", "SERVICE_TRANSPORT_OVERLAY_FILES", "__file__"])
      expect(content).toContain(term);
    expect((content.match(/```mermaid/g) || []).length).toBe(1);
    const update = read(`docs/content/docs/${locale}/features/update.mdx`);
    const architecture = read(`docs/content/docs/${locale}/reference/client-architecture.mdx`);
    const android = read(`docs/content/docs/${locale}/guide/android.mdx`);
    expect(update).toContain("updater-internals");
    expect(architecture).toContain("updater-internals");
    expect((architecture.match(/```mermaid/g) || []).length).toBe(3);
    expect(android).toContain(locale === "zh" ? "强行停止 BAAS" : "Force stop BAAS");
    expect(android).toContain("API 26");
    expect(android).toContain("8e38508f160a29d784125970c2dad00d3c9e347d");
    expect(JSON.parse(read(`docs/content/docs/${locale}/reference/meta.json`)).pages).toContain("updater-internals");
  }
});

test("updater diagrams, localized framework UI, search and language switching pass all display combinations", () => {
  expect(layout.cases).toBe(8);
  expect(layout.failures).toBe(0);
  expect(layout.results).toHaveLength(8);
  for (const [file, expected] of Object.entries(layout.testedSources)) expect(sha(read(file))).toBe(expected);
  expect(layout.searchIndexPath).toMatch(/^search-index\/[a-f0-9]{64}\.json$/);
  expect(layout.searchIndexSha256).toBe(sha(read("docs/out/" + layout.searchIndexPath)));
  const combinations = new Set<string>();
  for (const result of layout.results) {
    for (const field of ["searchNavigated", "emptySearchTranslated", "frameworkLabelsTranslated", "clientLanguageSwitch",
      "themeSwitch", "diagramZoomAndReset", "noOverflow", "passed"])
      expect(result[field as keyof typeof result]).toBe(true);
    expect(result.pageErrors).toEqual([]);
    combinations.add([result.locale, result.theme, result.mobile].join("/"));
  }
  expect(combinations.size).toBe(8);
});

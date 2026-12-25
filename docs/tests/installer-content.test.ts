import { expect, test } from "bun:test";
import { readFileSync, readdirSync, existsSync } from "node:fs";
import { createHash } from "node:crypto";
import { unified } from "unified";
import remarkParse from "remark-parse";
import captures from "../public/media/desktop/installer-manifest.json";
import privacyReview from "../evidence/privacy-review.json";
import baasxScreenshots from "../evidence/baasx-screenshots.json";
import appearanceScreenshots from "../evidence/legacy-appearance.json";
import readmeBanner from "../evidence/readme-banner.json";
import macosPrivacyReview from "../evidence/macos-gatekeeper-privacy-review.json";
import iconMatcherReview from "../evidence/icon-matcher-privacy-review.json";
import legacyBlur from "../evidence/legacy-media-blur.json";
import { readPublishedMedia } from "../scripts/published-media.mjs";
import publication from "../evidence/webp-publication.json";
import { plans as legacyBlurPlans } from "../scripts/blur-private-media.mjs";

const root = new URL("../../", import.meta.url);
const read = (path: string) => readFileSync(new URL(path, root), "utf8");
const documents = (locale: string) => read(`docs/content/docs/${locale}/reference/setup-toml.mdx`);

test("bilingual setup examples parse as the same complete current TOML schema", () => {
  const examples = ["en", "zh"].map((locale) => {
    const tree = unified().use(remarkParse).parse(documents(locale));
    const blocks = tree.children
      .filter((node) => node.type === "code")
      .filter((node) => node.lang === "toml");
    expect(blocks).toHaveLength(1);
    return Bun.TOML.parse(blocks[0].value) as Record<string, any>;
  });
  expect(examples[0]).toEqual(examples[1]);
  const example = examples[0];
  expect(Object.keys(example).sort()).toEqual([
    "general",
    "paths",
    "python",
    "repositories",
    "schema_version",
  ]);
  expect(example.schema_version).toBe(1);
  expect(Object.keys(example.general).sort()).toEqual([
    "channel",
    "current_baas_cpp_sha",
    "current_baas_sha",
    "debug",
    "force_launch",
    "get_remote_sha_method",
    "git_backend",
    "launch",
    "mirrorc_cdk",
    "no_update",
    "source_list",
    "transport",
    "transport_version",
  ]);
  expect(Object.keys(example.paths).sort()).toEqual(["baas_root_path", "tmp_path", "toolkit_path"]);
  expect(Object.keys(example.python).sort()).toEqual(["python_version", "runtime_path"]);
  expect(Object.keys(example.repositories).sort()).toEqual(["cpp_sources", "main_sources"]);
  expect(example.general.transport).toBe("websocket");
  expect(example.general.mirrorc_cdk).toBe("");
  expect(example.general.no_update).toBe(false);
  expect(example.general.launch).toBe(true);
  expect(example.python.runtime_path).toBe("default");
});

test("installer capture inventory has both languages and explicit blur provenance", () => {
  expect(captures.shots).toHaveLength(14);
  for (const locale of ["en", "zh"]) {
    const shots = captures.shots.filter((shot) => shot.locale === locale);
    expect(shots).toHaveLength(7);
    for (const shot of shots) {
      expect(shot.privacy).toContain("12px blur");
      expect(readPublishedMedia(shot.file).bytes.length).toBeGreaterThan(0);
    }
  }
  expect(JSON.stringify(captures)).not.toMatch(/WorkSpace|[A-Z]:\\Users\\/i);
  expect(captures.verified).toHaveLength(4);
  expect(new Set(captures.verified.map((check) => check.locale + check.scenario)).size).toBe(4);
  expect(captures.executableSha256).toMatch(/^[a-f0-9]{64}$/);
});

test("privacy review covers the current image inventory without publishing OCR text", () => {
  const directory = new URL("docs/public/", root);
  const digest = (value: string | Buffer) => createHash("sha256").update(value).digest("hex");
  const files = readdirSync(directory, { recursive: true, encoding: "utf8" })
    .filter((file) => /\.(png|jpe?g|gif|webp)$/i.test(file))
    .map((file) => file.replaceAll("\\", "/"));
  const inventory = files
    .map((file) => ({ file, sha256: digest(readFileSync(new URL(file, directory))) }))
    .sort((left, right) => left.file.localeCompare(right.file));
  // Keep the historical OCR review intact. Later captures have separate evidence.
  const additions = macosPrivacyReview.files;
  const expectedAdditions = ["blocked", "open-anyway", "privacy-security"].map(
    (name) => `media/desktop/zh/macos-gatekeeper-${name}.webp`
  );
  expect(additions.map((file) => file.file).sort()).toEqual(expectedAdditions.sort());
  expect(macosPrivacyReview.checkedAt).toBeTruthy();
  expect(macosPrivacyReview.method).toContain("Tesseract 5.5.0");
  expect(macosPrivacyReview.modelSha256).toBe("a5fcb6f0db1e1d6d8522f39db4e848f05984669172e584e8d76b6b3141e1f730");
  for (const addition of additions) {
    const current = inventory.find((file) => file.file === addition.file);
    const published = publication.files.find((file) => file.file === addition.file);
    expect(current?.sha256).toBe(addition.sha256);
    expect(published?.sha256).toBe(addition.sha256);
    expect(published?.frames).toBe(addition.frames);
    expect(addition.frames).toBe(1);
    expect(addition.unresolvedPatternFindings).toBe(0);
    expect(addition.visualReview).toBeTruthy();
  }
  const demoFiles = ["zh", "en"].flatMap((locale) =>
    ["quickstart", "configuration", "scheduler", "packs"].map(
      (name) => `media/baasx/${locale}/${name}.webp`
    )
  );
  expect(baasxScreenshots.files.map((file) => file.file).sort()).toEqual(demoFiles.sort());
  expect(baasxScreenshots.checkedAt).toBeTruthy();
  expect(baasxScreenshots.sourceRevision).toMatch(/^[a-f0-9]{40}$/);
  expect(baasxScreenshots.method).toContain("--demo");
  const appearanceFiles = ["en", "zh"].map(locale => `media/webui/${locale}/plugin-legacy.webp`);
  expect(appearanceScreenshots.files.map(capture => capture.file)).toEqual(appearanceFiles);
  for (const capture of [...baasxScreenshots.files, ...appearanceScreenshots.files]) {
    const published = publication.files.find((item) => item.file === capture.file);
    expect(inventory.find((item) => item.file === capture.file)?.sha256).toBe(capture.sha256);
    expect(published?.sha256).toBe(capture.sha256);
    expect(published?.frames).toBe(1);
    expect(capture.frames).toBe(1);
    expect(capture.visualReview).toBeTruthy();
  }
  // The README illustration has a vector original, independent of the historical screen captures.
  expect(readmeBanner.source).toBe("docs/assets/baas-tauri.svg");
  expect(digest(read(readmeBanner.source).replaceAll("\r\n", "\n"))).toBe(readmeBanner.sourceSha256);
  expect(readmeBanner.file).toBe("baas-tauri.webp");
  expect(inventory.find(item => item.file === readmeBanner.file)?.sha256).toBe(readmeBanner.sha256);
  expect(publication.files.find(item => item.file === readmeBanner.file)).toMatchObject({
    sha256: readmeBanner.sha256, width: 2160, height: 546, frames: 1, changedVisiblePixels: 0,
  });
  expect(readmeBanner.visualReview).toBeTruthy();
  const matcherFiles = iconMatcherReview.files.map((item) => item.file).sort();
  expect(matcherFiles).toHaveLength(7);
  expect(iconMatcherReview.checkedAt).toBeTruthy();
  expect(iconMatcherReview.method).toContain("OCR");
  for (const locale of ["en", "zh"]) {
    const guide = read(`docs/content/docs/${locale}/reference/icon-matcher.mdx`);
    const figures = Array.from(guide.matchAll(/src="\/(images\/icon-matcher\/[^"]+\.webp)"/g), (match) => match[1]);
    expect(figures.sort()).toEqual(matcherFiles);
  }
  for (const figure of iconMatcherReview.files) {
    expect(inventory.find((item) => item.file === figure.file)?.sha256).toBe(figure.sha256);
    expect(publication.files.find((item) => item.file === figure.file)).toMatchObject({
      sha256: figure.sha256, frames: 1, changedVisiblePixels: 0,
    });
    expect(figure.frames).toBe(1);
    expect(figure.unresolvedPatternFindings).toBe(0);
    expect(figure.visualReview).toBeTruthy();
    expect(figure).not.toHaveProperty("text");
  }
  const addedNames = new Set([...additions.map((file) => file.file), ...demoFiles, ...appearanceFiles, readmeBanner.file, ...matcherFiles]);
  const baselineInventory = inventory.filter((file) => !addedNames.has(file.file));
  const baselinePublication = {
    ...publication,
    files: publication.files.filter((file) => !addedNames.has(file.file)),
  };
  expect(privacyReview.inventorySha256).toBe(digest(JSON.stringify(baselineInventory)));
  expect(privacyReview.imageFiles).toBe(baselineInventory.length);
  expect(privacyReview.decodedFrames).toBeGreaterThanOrEqual(baselineInventory.length);
  expect(privacyReview.decodingFailures).toBe(0);
  expect(privacyReview.webpPublication.manifestSha256).toBe(digest(JSON.stringify(baselinePublication, null, 2) + "\n"));
  expect(privacyReview.webpPublication.files).toBe(baselineInventory.length);
  expect(publication.files).toHaveLength(inventory.length);
  expect(macosPrivacyReview).not.toHaveProperty("text");
  expect(privacyReview.unresolvedPatternFindings).toBe(0);
  expect(privacyReview).not.toHaveProperty("frames");
  expect(privacyReview).not.toHaveProperty("text");
  for (const finding of privacyReview.reviewedFindings) {
    expect(digest(readFileSync(new URL(finding.file, directory)))).toBe(finding.sha256);
    expect(finding.category).toBe("generic-path-placeholder");
  }
  expect(privacyReview.pendingVisualFindings).toHaveLength(0);
  expect(privacyReview.reviewedRedactions).toHaveLength(1);
  expect(privacyReview.publicationReviewComplete).toBe(false);
  expect(legacyBlur.files).toHaveLength(legacyBlurPlans.length);
  for (const plan of legacyBlurPlans) {
    const record = legacyBlur.files.find((file) => file.file === plan.file)!;
    expect(record).toMatchObject(plan);
    const published = publication.files.find(file => file.sourceFile === record.file);
    if (!published) {
      expect(existsSync(new URL(record.file, directory))).toBe(false);
      continue;
    }
    expect(published.sourceSha256).toBe(record.sha256);
    expect(readPublishedMedia(record.file, record.sha256).record.sha256).toBe(published.sha256);
    expect(record.sha256).not.toBe(record.sourceSha256);
    expect(record.outsideChangedPixels).toBe(0);
    expect(record.changedPixelsByRegion).toHaveLength(record.regions.length);
    expect(record.changedPixelsByRegion.every((count) => count > 0)).toBe(true);
    expect(record.visualReview?.checkedAt).toBeTruthy();
    expect(record.visualReview?.result).toBeTruthy();
    expect(privacyReview.reviewedRedactions.find((file) => file.file === published.file)?.sha256).toBe(
      published.sha256
    );
  }
}, 60_000);

test("published JSON and reader pages exclude local private workspace paths", () => {
  for (const relative of ["docs/public/", "docs/content/docs/"]) {
    const directory = new URL(relative, root);
    const files = readdirSync(directory, { recursive: true, encoding: "utf8" }).filter((file) =>
      /\.(json|mdx)$/i.test(file)
    );
    for (const file of files) {
      const content = readFileSync(new URL(file.replaceAll("\\", "/"), directory), "utf8");
      expect(content).not.toMatch(/[a-z]:[\\/]+(?:workspace|users)[\\/]|\.codex_tmp/i);
    }
  }
});

test("reader pages exclude authoring instructions and the rejected contrast formula", () => {
  const directory = new URL("docs/content/docs/", root);
  const files = readdirSync(directory, { recursive: true, encoding: "utf8" }).filter((file) =>
    file.endsWith(".mdx")
  );
  for (const file of files) {
    const content = readFileSync(new URL(file.replaceAll("\\", "/"), directory), "utf8");
    expect(content).not.toMatch(
      /本套文档以当前|本次更新的验证边界|Capture and Validation Boundary|This Refresh's Verification Boundary/
    );
    expect(content).not.toMatch(/不是[^。\n]{0,120}而是/);
  }
  for (const locale of ["en", "zh"]) {
    const index = read(`docs/content/docs/${locale}/index.mdx`);
    expect(index).not.toContain("browser language preferences");
    expect(index).not.toContain("文档入口优先");
  }
});

import { readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { checkReleaseVersion } from "./release-version-files.mjs";
import { parseUpdateLog } from "./update-log.mjs";

try {
  const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
  const release = checkReleaseVersion(root, process.argv[2] ?? process.env.GITHUB_REF_NAME);
  const notes = parseUpdateLog(readFileSync(path.join(root, "UPDATE.md"), "utf8"));
  if (!notes.get(release.canonical))
    throw new Error(`Add a nonempty "## ${release.canonical}" section to UPDATE.md before tagging`);
  console.log(JSON.stringify(release));
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
}

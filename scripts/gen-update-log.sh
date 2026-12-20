#!/usr/bin/env bash

set -euo pipefail

CHANGELOG_FILE="UPDATE.md"

if [[ ! -f "$CHANGELOG_FILE" ]]; then
  echo "❌ File not existed: $CHANGELOG_FILE" >&2
  exit 1
fi

UPDATE_LOGS=$(node --input-type=module <<'NODE'
import { readFileSync } from 'node:fs';
import { parseUpdateLog, resolveUpdateLog, resolveUpdateLogDefault } from './scripts/update-log.mjs';
import { parseReleaseVersion } from './src/shared/ReleaseVersion.mjs';
const tag = process.env.GITHUB_REF_NAME;
const version = parseReleaseVersion(tag, { allowLegacy: true });
// Only manual recovery on main can supply a missing section for an existing tag.
// Prefer the tagged notes and never substitute another version's changelog.
if (version && process.env.GITHUB_EVENT_NAME === 'workflow_dispatch' &&
    process.env.GITHUB_REF === 'refs/heads/main' &&
    !parseUpdateLog(readFileSync('UPDATE.md', 'utf8')).get(version.canonical)) {
  process.chdir(process.env.GITHUB_WORKSPACE);
}
const notes = version ? await resolveUpdateLog(tag) : await resolveUpdateLogDefault();
if (version && !notes) throw new Error(`Empty update notes for ${tag}`);
console.log(notes);
NODE
)

if [[ -z "$UPDATE_LOGS" ]]; then
  echo "⚠️ UPDATE CONTENT NOT FOUND"
  exit 0
fi

echo "✅ The Log is as below："
echo "----------------------------------------"
echo "$UPDATE_LOGS"
echo "----------------------------------------"

# WITH ACTION
if [[ -n "${GITHUB_ENV:-}" ]]; then
  marker="BAAS_CHANGELOG_${RANDOM}_${RANDOM}"
  {
    echo "UPDATE_LOGS<<$marker"
    echo "$UPDATE_LOGS"
    echo "$marker"
  } >> "$GITHUB_ENV"
  echo "✅ Written to GitHub EnvVar UPDATE_LOGS"
fi

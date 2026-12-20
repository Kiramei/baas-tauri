import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import manifest from "../evidence/baasx-screenshots.json";
import metadata from "../package.json";

const pages = {
  index: "quickstart",
  configuration: "configuration",
  scheduler: "scheduler",
  "command-packs": "packs",
};

test("the BAASX manual ships local demo screenshots without a browser terminal", () => {
  expect(metadata.dependencies).not.toHaveProperty("@xterm/xterm");
  expect(metadata.dependencies).not.toHaveProperty("@xterm/addon-fit");
  const captures = new Set(manifest.files.map(({ file }) => file));
  for (const locale of ["zh", "en"]) {
    for (const [page, name] of Object.entries(pages)) {
      const source = readFileSync(
        new URL(`../content/docs/${locale}/baasx/${page}.mdx`, import.meta.url),
        "utf8"
      );
      const file = `media/baasx/${locale}/${name}.webp`;
      expect(captures.has(file)).toBe(true);
      expect(source).toContain(`src="/${file}"`);
      expect(source).not.toMatch(/BaasxTerminalDemo|网页演示|browser terminal/i);
      if (page === "index") expect(source).toContain(`baasx --demo --lang ${locale}`);
    }
  }
});

// Plinth loads extensions from user storage. Development fixtures belong only in tests.
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const fixtureIds = ["writer.interview", "writer.questions", "example.notebook", "example.warm-paper"];

export function checkPluginPayload(directory) {
  for (const entry of readdirSync(directory, { withFileTypes: true })) {
    const path = join(directory, entry.name);
    const name = entry.name.toLowerCase();
    if (name === "plugin.json") throw new Error(`Unexpected packaged extension manifest: ${path}`);
    if (entry.isDirectory()) {
      checkPluginPayload(path);
    } else if (entry.isFile() && name.endsWith(".zip")) {
      // ZIP filenames are visible in the central directory even with compressed contents.
      if (/plugin\.json/i.test(readFileSync(path, "latin1"))) throw new Error(`Unexpected extension ZIP: ${path}`);
    } else if (entry.isFile() && ["plinth", "plinth.exe", "plinth_web_bg.wasm"].includes(name)) {
      const bytes = readFileSync(path);
      // Check known standalone IDs as well as manifests from future example packages.
      const id = fixtureIds.find(value => bytes.includes(value))
        ?? /plinth\.example\.[a-z0-9_.-]+|"id"\s*:\s*"example\.[a-z0-9_.-]+"/.exec(bytes.toString("latin1"))?.[0];
      if (id) throw new Error(`Development extension ${id} embedded in ${path}`);
    }
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  checkPluginPayload(process.argv[2]);
}

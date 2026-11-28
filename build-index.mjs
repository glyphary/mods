// Rewrites index.json from the plugin folders in this repository.
// Entries that point at another repository (they have a `repo`) are kept as they are.
import { createHash } from "node:crypto";
import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";

const AUTHOR = "Glyphary";
const previous = existsSync("index.json") ? JSON.parse(readFileSync("index.json", "utf8")).plugins : [];
const sha256 = (path) => createHash("sha256").update(readFileSync(path)).digest("hex");

const local = readdirSync(".", { withFileTypes: true })
  .filter((entry) => entry.isDirectory() && existsSync(`${entry.name}/plugin.json`))
  .map(({ name: path }) => {
    const manifest = JSON.parse(readFileSync(`${path}/plugin.json`, "utf8"));
    // The same files Glyphary reads from a manifest: the module, styles, templates, and command modules.
    const named = [
      "plugin.json",
      manifest.module,
      ...(manifest.styles ?? []),
      ...(manifest.commands ?? []).flatMap((command) => [command.template, command.wasm?.module]),
    ].filter(Boolean);

    if (manifest.id !== path) {
      throw new Error(`${path}/plugin.json has id ${manifest.id}; the folder must carry the same name`);
    }

    return {
      id: manifest.id,
      name: manifest.name,
      description: manifest.description ?? "",
      author: AUTHOR,
      version: manifest.version ?? "",
      permissions: manifest.permissions ?? [],
      path,
      files: [...new Set(named)].map((file) => ({ path: file, sha256: sha256(`${path}/${file}`) })),
    };
  });

const plugins = [...local, ...previous.filter((entry) => entry.repo)].sort((a, b) => a.name.localeCompare(b.name));

writeFileSync("index.json", `${JSON.stringify({ plugins }, null, 2)}\n`);
console.log(`index.json lists ${plugins.length} plugins`);

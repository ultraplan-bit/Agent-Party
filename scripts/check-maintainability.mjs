// File-size review inventory. This is a review aid, not a pass/fail test:
// cohesive operations and declarative catalogs can legitimately be large.
import { readdir, readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const roots = [
  "src",
  "src-tauri/src",
  "crates/agent-party-core/src",
  "crates/agent-party-cli/src",
  "tests",
  "src-tauri/tests",
  "crates/agent-party-cli/tests",
  "scripts",
  ".github",
];
const code = /\.(?:rs|tsx?|[cm]?js|py)$/;
const isTest = (file) =>
  file.split("/").includes("tests") || /(?:\.test\.|\.spec\.|(?:^|[_/])tests\.rs$)/.test(file);
const isCatalog = (file) =>
  /^src\/config\/.*(?:Presets|Templates)\.[jt]s$/.test(file) ||
  file === "src/config/piModelCatalog.ts" ||
  file.startsWith("src/icons/extracted/") ||
  file.startsWith("crates/agent-party-core/src/database/model_pricing/");

async function filesIn(directory) {
  const entries = await readdir(path.join(root, directory), { withFileTypes: true });
  const children = await Promise.all(entries.map(async (entry) => {
    const file = `${directory}/${entry.name}`;
    if (entry.isDirectory()) return filesIn(file);
    return entry.isFile() && code.test(file) ? [file] : [];
  }));
  return children.flat();
}

const files = (await Promise.all(roots.map(filesIn))).flat();
const inventory = await Promise.all(files.map(async (file) => {
  const source = (await readFile(path.join(root, file), "utf8")).replace(/\r\n/g, "\n");
  const lines = source.trimEnd().split("\n").length;
  const category = isTest(file) ? "test" : isCatalog(file) ? "catalog" : "code";
  // Only discount a trailing inline test module. Earlier cfg(test) helpers do
  // not mark the end of production code and must not hide later operations.
  const testStart = source.search(/^#\[cfg\(test\)\]\nmod tests \{/m);
  const productionLines = category === "test" ? 0
    : testStart < 0 ? lines : source.slice(0, testStart).trimEnd().split("\n").length;
  return { file, category, lines, productionLines };
}));
inventory.sort((left, right) => right.productionLines - left.productionLines || left.file.localeCompare(right.file));
if (process.argv.includes("--json")) {
  console.log(JSON.stringify(inventory, null, 2));
} else {
  const candidates = inventory.filter((item) => item.category === "code" && item.productionLines > 800);
  console.log(`${inventory.length} source/test files; ${candidates.length} production files above the 800-line review threshold.`);
  console.log("Review responsibilities, dependencies, and change frequency before splitting. Catalogs and tests are counted separately.");
  for (const item of candidates) console.log(`${String(item.productionLines).padStart(5)}  ${item.file}`);
}

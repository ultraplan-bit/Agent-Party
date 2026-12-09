import { execFileSync } from "node:child_process";
import {
  copyFileSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
const icons = join(root, "src-tauri/icons");
const tray = join(icons, "tray/macos");
const cli = join(root, "node_modules/@tauri-apps/cli/tauri.js");
const generate = (...args) =>
  execFileSync(process.execPath, [cli, "icon", ...args], {
    cwd: root,
    stdio: "inherit",
  });

// The same SVG is imported by the sidebar, About page and both HTML entries.
generate(
  join(root, "src/assets/icons/logo.svg"),
  "--output",
  icons,
  "--ios-color",
  "#36343D",
);

// Windows development builds may use the first ICO directory entry.
const icoPath = join(icons, "icon.ico");
const ico = readFileSync(icoPath);
const count = ico.readUInt16LE(4);
if (ico.readUInt16LE(0) !== 0 || ico.readUInt16LE(2) !== 1) {
  throw new Error("Generated Windows icon has an invalid ICO header");
}
const entries = Array.from({ length: count }, (_, index) =>
  ico.subarray(6 + index * 16, 6 + (index + 1) * 16),
);
if (!entries.some((entry) => entry[0] === 32 && entry[1] === 32)) {
  throw new Error("Generated Windows icon is missing its 32px layer");
}
entries.sort((a, b) => Number(b[0] === 32) - Number(a[0] === 32));
writeFileSync(
  icoPath,
  Buffer.concat([ico.subarray(0, 6), ...entries, ico.subarray(6 + count * 16)]),
);

const temporary = mkdtempSync(join(tmpdir(), "agent-party-tray-"));
try {
  generate(
    join(tray, "status-template.svg"),
    "--png",
    "24,48,72",
    "--output",
    temporary,
  );
  for (const [size, filename] of [
    [24, "statusTemplate.png"],
    [48, "statusTemplate@2x.png"],
    [72, "statusbar_template_3x.png"],
  ]) {
    copyFileSync(join(temporary, `${size}x${size}.png`), join(tray, filename));
  }
} finally {
  rmSync(temporary, { recursive: true, force: true });
}

// Keep this tool self-contained so it can also be opened directly from disk.
const toolPath = join(root, "docs/tools/deeplink-generator.html");
let tool = readFileSync(toolPath, "utf8");
for (const [pattern, size] of [
  [/(<link rel="icon" href=")data:image\/png;base64,[^"]+("\s*>)/, 32],
  [
    /(<div class="brand"><img src=")data:image\/png;base64,[^"]+(" alt="">)/,
    64,
  ],
]) {
  if (!pattern.test(tool)) {
    throw new Error(
      "Cannot locate an embedded brand icon in the deep-link tool",
    );
  }
  const image = readFileSync(join(icons, `${size}x${size}.png`)).toString(
    "base64",
  );
  tool = tool.replace(
    pattern,
    (_, before, after) => `${before}data:image/png;base64,${image}${after}`,
  );
}
writeFileSync(toolPath, tool);

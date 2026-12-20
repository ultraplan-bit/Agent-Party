#!/usr/bin/env node
/**
 * Download, checksum-verify, and stage official CLIProxyAPI release archive(s)
 * into `src-tauri/resources/cpa-core/` for bundling with Agent Party.
 *
 * Notice:
 * - Upstream: https://github.com/router-for-me/CLIProxyAPI (MIT License)
 * - Linux targets MUST use the standard `.tar.gz` build (NOT `_no-plugin.tar.gz`)
 *   so dynamic CPA plugins remain supported (`X-CPA-SUPPORT-PLUGIN: true`).
 *
 * Usage:
 *   node scripts/prepare-bundled-cpa.mjs
 *   node scripts/prepare-bundled-cpa.mjs --target windows-x86_64
 *   node scripts/prepare-bundled-cpa.mjs --target macos-universal
 *   node scripts/prepare-bundled-cpa.mjs --target all
 */

import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const CORE_VERSION = "8.1.29";

const RELEASE_BASE_URL = `https://github.com/router-for-me/CLIProxyAPI/releases/download/v${CORE_VERSION}`;

export const ARTIFACTS = {
  "windows-x86_64": {
    assetName: `CLIProxyAPI_${CORE_VERSION}_windows_amd64.zip`,
    sha256: "31496f6cf6abf9ae1ec44d2dab5ea9e8af17153a807353c9676e49bd809c938e",
  },
  "windows-aarch64": {
    assetName: `CLIProxyAPI_${CORE_VERSION}_windows_aarch64.zip`,
    sha256: "fb69c4d228992b9c2d1744091ec18dcfbccda92a8c4bd1b0c792c689b0650bef",
  },
  "macos-aarch64": {
    assetName: `CLIProxyAPI_${CORE_VERSION}_darwin_aarch64.tar.gz`,
    sha256: "cb86a78166cf96ba8f11dc350f729f7e72a66ec55af1f3bf0f4683d9b032b84f",
  },
  "macos-x86_64": {
    assetName: `CLIProxyAPI_${CORE_VERSION}_darwin_amd64.tar.gz`,
    sha256: "a5e402801a2e8151f27a6947578d551e314bdf4395e314d103d07c33921dc923",
  },
  "linux-x86_64": {
    assetName: `CLIProxyAPI_${CORE_VERSION}_linux_amd64.tar.gz`,
    sha256: "bcc6d6e4a47312ff8cdee2e269419f80210c84b88422f53a44f6591cb7176a77",
  },
  "linux-aarch64": {
    assetName: `CLIProxyAPI_${CORE_VERSION}_linux_aarch64.tar.gz`,
    sha256: "2b2923083189a753878780e6aa58108e5436a37af9386fc0e59296f58fc603d9",
  },
};

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(__dirname, "..");
const DEFAULT_OUTPUT_DIR = path.join(
  REPO_ROOT,
  "src-tauri",
  "resources",
  "cpa-core",
);

function detectHostTarget() {
  const platform = process.platform;
  const arch = process.arch;
  if (platform === "win32" && arch === "x64") return "windows-x86_64";
  if (platform === "win32" && arch === "arm64") return "windows-aarch64";
  if (platform === "darwin" && arch === "arm64") return "macos-aarch64";
  if (platform === "darwin" && arch === "x64") return "macos-x86_64";
  if (platform === "linux" && arch === "x64") return "linux-x86_64";
  if (platform === "linux" && arch === "arm64") return "linux-aarch64";
  throw new Error(`Unsupported host platform/arch: ${platform}/${arch}`);
}

function resolveTargets(spec) {
  const normalized = (spec || "").trim().toLowerCase();
  if (!normalized) return [detectHostTarget()];
  if (normalized === "all") return Object.keys(ARTIFACTS);
  if (normalized === "macos-universal" || normalized === "universal-apple-darwin") {
    return ["macos-aarch64", "macos-x86_64"];
  }
  const aliases = {
    "x86_64-pc-windows-msvc": "windows-x86_64",
    "aarch64-pc-windows-msvc": "windows-aarch64",
    "aarch64-apple-darwin": "macos-aarch64",
    "x86_64-apple-darwin": "macos-x86_64",
    "x86_64-unknown-linux-gnu": "linux-x86_64",
    "aarch64-unknown-linux-gnu": "linux-aarch64",
  };
  const items = normalized.split(",").map((s) => aliases[s.trim()] ?? s.trim());
  for (const item of items) {
    if (!Object.prototype.hasOwnProperty.call(ARTIFACTS, item)) {
      throw new Error(
        `Unknown CPA target '${item}'. Expected one of: ${Object.keys(ARTIFACTS).join(", ")}, macos-universal, all`,
      );
    }
  }
  return [...new Set(items)];
}

function sha256File(filePath) {
  const hash = crypto.createHash("sha256");
  hash.update(fs.readFileSync(filePath));
  return hash.digest("hex");
}

function sha256Bytes(bytes) {
  return crypto.createHash("sha256").update(bytes).digest("hex");
}

function defaultCacheDir() {
  if (process.env.AGENT_PARTY_CPA_CACHE_DIR) {
    return path.resolve(process.env.AGENT_PARTY_CPA_CACHE_DIR);
  }
  return path.join(os.homedir(), ".agent-party", "cpa", "cache");
}

async function fetchBuffer(url) {
  const res = await fetch(url, {
    redirect: "follow",
    headers: { "User-Agent": "agent-party-build-script" },
  });
  if (!res.ok) {
    throw new Error(`HTTP ${res.status} fetching ${url}`);
  }
  return Buffer.from(await res.arrayBuffer());
}

async function verifyAgainstUpstreamChecksums(targets) {
  const url = `${RELEASE_BASE_URL}/checksums.txt`;
  const text = (await fetchBuffer(url)).toString("utf8");
  const upstream = new Map();
  for (const line of text.split(/\r?\n/)) {
    const match = line.trim().match(/^([0-9a-f]{64})\s+(.+)$/i);
    if (match) {
      upstream.set(match[2].trim(), match[1].toLowerCase());
    }
  }
  for (const target of targets) {
    const { assetName, sha256 } = ARTIFACTS[target];
    if (assetName.includes("_no-plugin")) {
      throw new Error(`Refusing to bundle non-plugin CPA asset: ${assetName}`);
    }
    const remoteHash = upstream.get(assetName);
    if (!remoteHash) {
      throw new Error(`Upstream checksums.txt is missing ${assetName}`);
    }
    if (remoteHash !== sha256) {
      throw new Error(
        `Pinned SHA-256 mismatch against upstream checksums.txt for ${assetName}: pinned=${sha256}, upstream=${remoteHash}`,
      );
    }
  }
}

function parseArgs(argv) {
  const opts = {
    target: process.env.AGENT_PARTY_CPA_TARGET || "",
    outputDir: DEFAULT_OUTPUT_DIR,
    cacheDir: defaultCacheDir(),
    keepOther: false,
    skipChecksumsFetch: false,
  };
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "--target" && argv[i + 1]) {
      opts.target = argv[++i];
    } else if (arg === "--output-dir" && argv[i + 1]) {
      opts.outputDir = path.resolve(argv[++i]);
    } else if (arg === "--cache-dir" && argv[i + 1]) {
      opts.cacheDir = path.resolve(argv[++i]);
    } else if (arg === "--keep-other") {
      opts.keepOther = true;
    } else if (arg === "--offline") {
      opts.skipChecksumsFetch = true;
    } else if (arg === "--help" || arg === "-h") {
      console.log(
        "Usage: node scripts/prepare-bundled-cpa.mjs [--target <target|macos-universal|all>] [--output-dir <dir>] [--cache-dir <dir>] [--keep-other] [--offline]",
      );
      process.exit(0);
    } else {
      throw new Error(`Unknown argument: ${arg}`);
    }
  }
  return opts;
}

async function ensureCachedArchive(target, cacheDir) {
  const { assetName, sha256 } = ARTIFACTS[target];
  fs.mkdirSync(cacheDir, { recursive: true });
  const cachedPath = path.join(cacheDir, assetName);
  if (fs.existsSync(cachedPath)) {
    const existingSha = sha256File(cachedPath);
    if (existingSha === sha256) {
      console.log(`[cpa] Using cached ${assetName} (${sha256.slice(0, 12)}…)`);
      return cachedPath;
    }
    console.warn(`[cpa] Cached ${assetName} digest mismatch; re-downloading`);
  }

  const url = `${RELEASE_BASE_URL}/${assetName}`;
  console.log(`[cpa] Downloading ${url}…`);
  const bytes = await fetchBuffer(url);
  const actualSha = sha256Bytes(bytes);
  if (actualSha !== sha256) {
    throw new Error(
      `SHA-256 mismatch for ${assetName}: expected ${sha256}, received ${actualSha}`,
    );
  }
  const tmpPath = `${cachedPath}.${process.pid}.tmp`;
  fs.writeFileSync(tmpPath, bytes);
  fs.renameSync(tmpPath, cachedPath);
  console.log(`[cpa] Verified ${assetName} (${bytes.length} bytes)`);
  return cachedPath;
}

const WINDOWS_WIX_GUIDS = {
  "windows-x86_64": "E7B48E24-8F43-4F2A-A39C-7145B2A9A101",
  "windows-aarch64": "E7B48E24-8F43-4F2A-A39C-7145B2A9A102",
};

function xmlEscape(input) {
  return String(input)
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&apos;");
}

function writeWindowsWixFragment(target, archivePath) {
  const guid = WINDOWS_WIX_GUIDS[target];
  if (!guid) return;
  const assetName = ARTIFACTS[target].assetName;
  const wixOutPath = path.join(
    REPO_ROOT,
    "src-tauri",
    "wix",
    "cpa-core.generated.wxs",
  );
  const content = [
    '<?xml version="1.0" encoding="UTF-8"?>',
    '<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">',
    "  <Fragment>",
    '    <DirectoryRef Id="INSTALLDIR">',
    '      <Directory Id="CpaCoreDir" Name="cpa-core">',
    `        <Component Id="CpaCoreArchive" Guid="${guid}" Win64="yes">`,
    `          <File Id="CpaCoreArchiveFile" Source="${xmlEscape(archivePath)}" Name="${xmlEscape(assetName)}" KeyPath="no" Checksum="yes" />`,
    '          <RemoveFolder Id="RemoveCpaCoreDir" Directory="CpaCoreDir" On="uninstall" />',
    '          <RegistryValue Root="HKCU" Key="Software\\agentparty\\Agent Party" Name="CpaCoreArchive" Type="integer" Value="1" KeyPath="yes" />',
    "        </Component>",
    "      </Directory>",
    "    </DirectoryRef>",
    '    <ComponentGroup Id="CpaCoreGroup">',
    '      <ComponentRef Id="CpaCoreArchive" />',
    "    </ComponentGroup>",
    "  </Fragment>",
    "</Wix>",
    "",
  ].join("\n");
  fs.mkdirSync(path.dirname(wixOutPath), { recursive: true });
  const existing = fs.existsSync(wixOutPath)
    ? fs.readFileSync(wixOutPath, "utf8")
    : null;
  if (existing !== content) {
    fs.writeFileSync(wixOutPath, content, "utf8");
  }
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  const targets = resolveTargets(opts.target);
  console.log(
    `[cpa] Preparing CLIProxyAPI v${CORE_VERSION} for targets: ${targets.join(", ")}`,
  );

  fs.mkdirSync(opts.outputDir, { recursive: true });
  const keepNames = new Set(targets.map((t) => ARTIFACTS[t].assetName));

  // Verify pinned hashes against official checksums.txt when downloading fresh assets.
  const needsDownload = targets.some((t) => {
    const p = path.join(opts.cacheDir, ARTIFACTS[t].assetName);
    return !fs.existsSync(p) || sha256File(p) !== ARTIFACTS[t].sha256;
  });
  if (needsDownload && !opts.skipChecksumsFetch) {
    await verifyAgainstUpstreamChecksums(targets);
  }

  if (!opts.keepOther) {
    for (const entry of fs.readdirSync(opts.outputDir)) {
      if (
        entry === "bundled-checksums.json" ||
        ((entry.endsWith(".zip") || entry.endsWith(".tar.gz")) &&
          !keepNames.has(entry))
      ) {
        fs.unlinkSync(path.join(opts.outputDir, entry));
      }
    }
  }

  for (const target of targets) {
    const { assetName, sha256 } = ARTIFACTS[target];
    const dest = path.join(opts.outputDir, assetName);
    if (fs.existsSync(dest) && sha256File(dest) === sha256) {
      console.log(`[cpa] Already staged ${assetName}`);
      continue;
    }
    const cached = await ensureCachedArchive(target, opts.cacheDir);
    const tmpDest = `${dest}.${process.pid}.tmp`;
    fs.copyFileSync(cached, tmpDest);
    fs.renameSync(tmpDest, dest);
    console.log(`[cpa] Staged ${dest}`);
  }

  if (
    path.resolve(opts.outputDir) === path.resolve(DEFAULT_OUTPUT_DIR) &&
    targets.length === 1 &&
    Object.prototype.hasOwnProperty.call(WINDOWS_WIX_GUIDS, targets[0])
  ) {
    writeWindowsWixFragment(
      targets[0],
      path.join(opts.outputDir, ARTIFACTS[targets[0]].assetName),
    );
  }
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  main().catch((err) => {
    console.error(`[cpa] Failed: ${err?.message || err}`);
    process.exit(1);
  });
}

#!/usr/bin/env node
// Validate the project-owned Scoop bucket without requiring PowerShell.
// Optionally pass a release SHA256SUMS file to verify both portable ZIP hashes:
//   node tools/check-scoop-manifest.mjs /tmp/kensaku-release/SHA256SUMS

import { readFileSync } from "node:fs";

const errors = [];

function check(condition, message) {
  if (!condition) errors.push(message);
}

function readJson(path) {
  try {
    return JSON.parse(readFileSync(path, "utf8"));
  } catch (error) {
    errors.push(`${path}: ${error.message}`);
    return null;
  }
}

function semver(value) {
  const match = /^(\d+)\.(\d+)\.(\d+)$/.exec(value || "");
  return match ? match.slice(1).map(Number) : null;
}

function compareSemver(left, right) {
  for (let index = 0; index < left.length; index += 1) {
    if (left[index] !== right[index]) return left[index] - right[index];
  }
  return 0;
}

const manifest = readJson("bucket/kensaku.json");
const pkg = readJson("package.json");
if (!manifest || !pkg) {
  console.error(`Scoop manifest validation failed:\n- ${errors.join("\n- ")}`);
  process.exit(1);
}

const version = manifest.version;
const manifestSemver = semver(version);
const packageSemver = semver(pkg.version);
const architectures = { "64bit": "x64", arm64: "arm64" };
const releaseBase = `https://github.com/yjid/kensaku/releases/download/v${version}`;
const allowedKeys = new Set([
  "$schema",
  "version",
  "description",
  "homepage",
  "license",
  "notes",
  "architecture",
  "bin",
  "shortcuts",
  "persist",
  "post_install",
  "post_uninstall",
  "checkver",
  "autoupdate",
]);

check(manifestSemver !== null, "manifest version must use MAJOR.MINOR.PATCH format");
check(packageSemver !== null, "package.json version must use MAJOR.MINOR.PATCH format");
if (manifestSemver && packageSemver) {
  check(compareSemver(manifestSemver, packageSemver) <= 0, `manifest version ${version} cannot be newer than package.json ${pkg.version}`);
}
check(manifest.$schema === "https://raw.githubusercontent.com/ScoopInstaller/Scoop/master/schema.json", "unexpected Scoop schema URL");
check(manifest.homepage === "https://github.com/yjid/kensaku", "unexpected homepage");
check(manifest.license === "MIT", "license must be MIT");
check(typeof manifest.description === "string" && manifest.description.length > 0, "description is required");
check(manifest.bin === "kensaku.exe", "bin must point to kensaku.exe");
check(JSON.stringify(manifest.shortcuts) === JSON.stringify([["kensaku.exe", "Kensaku"]]), "Start-menu shortcut is missing");
check(manifest.persist === "data", "portable data directory must persist");
check(manifest.checkver?.github === "https://github.com/yjid/kensaku", "checkver must track the Kensaku repository");
check(manifest.autoupdate?.hash?.url === "$baseurl/SHA256SUMS", "autoupdate must read hashes from SHA256SUMS");
check(!("url" in manifest), "top-level url conflicts with architecture-specific URLs");
check(!("hash" in manifest), "top-level hash conflicts with architecture-specific hashes");
check(!("installer" in manifest), "portable ZIP must be extracted directly, not installed");
check(Array.isArray(manifest.notes) && manifest.notes.every((note) => typeof note === "string"), "notes must be an array of strings");
check(Array.isArray(manifest.post_install) && manifest.post_install.every((line) => typeof line === "string"), "post_install must be an array of PowerShell lines");
check(Array.isArray(manifest.post_uninstall) && manifest.post_uninstall.every((line) => typeof line === "string"), "post_uninstall must be an array of PowerShell lines");

for (const key of Object.keys(manifest)) {
  check(allowedKeys.has(key), `unsupported top-level key: ${key}`);
}

const manifestArchitectures = Object.keys(manifest.architecture || {}).sort();
check(
  JSON.stringify(manifestArchitectures) === JSON.stringify(Object.keys(architectures).sort()),
  `architectures must be exactly ${Object.keys(architectures).join(" and ")}`,
);

const expectedAssets = {};
for (const [scoopArch, assetArch] of Object.entries(architectures)) {
  const entry = manifest.architecture?.[scoopArch];
  const filename = `kensaku-portable-${version}-${assetArch}.zip`;
  const expectedUrl = `${releaseBase}/${filename}`;
  expectedAssets[scoopArch] = filename;

  check(entry?.url === expectedUrl, `${scoopArch} URL must be ${expectedUrl}`);
  check(typeof entry?.hash === "string" && /^[a-f0-9]{64}$/.test(entry.hash), `${scoopArch} hash must be a lowercase SHA-256`);
  check(
    manifest.autoupdate?.architecture?.[scoopArch]?.url ===
      `https://github.com/yjid/kensaku/releases/download/v$version/kensaku-portable-$version-${assetArch}.zip`,
    `${scoopArch} autoupdate URL does not match the portable asset naming convention`,
  );
}

const sumsPath = process.argv[2];
if (sumsPath) {
  let sums;
  try {
    sums = readFileSync(sumsPath, "utf8");
  } catch (error) {
    errors.push(`${sumsPath}: ${error.message}`);
  }

  if (sums !== undefined) {
    const hashes = new Map();
    for (const line of sums.split(/\r?\n/)) {
      const match = /^([a-f0-9]{64})\s+\*?\.\/(.+)$/.exec(line.trim());
      if (match) hashes.set(match[2], match[1]);
    }

    for (const [scoopArch, filename] of Object.entries(expectedAssets)) {
      const expectedHash = manifest.architecture?.[scoopArch]?.hash;
      check(hashes.get(filename) === expectedHash, `${scoopArch} hash does not match ${filename} in ${sumsPath}`);
    }
  }
}

if (errors.length > 0) {
  console.error(`Scoop manifest validation failed:\n- ${errors.join("\n- ")}`);
  process.exit(1);
}

console.log(`Scoop manifest OK: Kensaku ${version}, x64 + ARM64${sumsPath ? ", hashes verified" : ""}.`);

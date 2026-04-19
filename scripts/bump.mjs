#!/usr/bin/env node
// Atomically bump the project version everywhere it appears:
//   - Cargo.toml
//   - packages/npm/package.json#version
//   - every `optionalDependencies` entry in packages/npm/package.json
//
// Usage:
//   node scripts/bump.mjs 0.2.0
//
// Does not tag or commit — run `git commit -am 'release: v0.2.0' && git tag v0.2.0`
// afterwards when you're ready to ship.

import { readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";

const [, , rawVersion] = process.argv;
if (!rawVersion) {
  console.error("usage: node scripts/bump.mjs <new-version>");
  process.exit(1);
}
const version = rawVersion.replace(/^v/, "");
if (!/^\d+\.\d+\.\d+(-[A-Za-z0-9.-]+)?$/.test(version)) {
  console.error(`bump: "${version}" is not a valid semver.`);
  process.exit(1);
}

const repo = resolve(import.meta.dirname, "..");

function updateCargo() {
  const path = resolve(repo, "Cargo.toml");
  const text = readFileSync(path, "utf8");
  const next = text.replace(
    /^(version\s*=\s*)"[^"]+"/m,
    (_, p) => `${p}"${version}"`,
  );
  if (next === text) throw new Error("Cargo.toml: version line not found");
  writeFileSync(path, next);
  console.log(`  ✓ Cargo.toml`);
}

function updatePackageJson() {
  const path = resolve(repo, "packages/npm/package.json");
  const pkg = JSON.parse(readFileSync(path, "utf8"));
  pkg.version = version;
  if (pkg.optionalDependencies) {
    for (const name of Object.keys(pkg.optionalDependencies)) {
      pkg.optionalDependencies[name] = version;
    }
  }
  // Preserve trailing newline.
  writeFileSync(path, JSON.stringify(pkg, null, 2) + "\n");
  console.log(`  ✓ packages/npm/package.json`);
  if (pkg.optionalDependencies) {
    for (const name of Object.keys(pkg.optionalDependencies)) {
      console.log(`    ↳ optionalDependencies.${name}`);
    }
  }
}

console.log(`Bumping to ${version}:\n`);
updateCargo();
updatePackageJson();
console.log("\nDone. Next steps:");
console.log("  cargo check               # refresh Cargo.lock");
console.log(`  git commit -am "release: v${version}"`);
console.log(`  git tag v${version}`);
console.log(`  git push && git push --tags`);

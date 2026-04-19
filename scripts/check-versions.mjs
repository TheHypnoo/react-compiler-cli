#!/usr/bin/env node
// Verifies that every place the project version appears is in sync:
//   - Cargo.toml
//   - packages/npm/package.json#version
//   - every `optionalDependencies` entry in packages/npm/package.json
//
// Run in CI on every PR (see .github/workflows/ci.yml).

import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const repo = resolve(import.meta.dirname, "..");

function cargoVersion() {
  const text = readFileSync(resolve(repo, "Cargo.toml"), "utf8");
  const m = text.match(/^version\s*=\s*"([^"]+)"/m);
  if (!m) throw new Error("Cargo.toml: `version = \"...\"` not found");
  return m[1];
}

const cargoV = cargoVersion();
const pkg = JSON.parse(readFileSync(resolve(repo, "packages/npm/package.json"), "utf8"));
const pkgV = pkg.version;
const optDeps = Object.entries(pkg.optionalDependencies ?? {});

let ok = true;
function check(label, actual, expected) {
  const mark = actual === expected ? "✓" : "✗";
  console.log(`  ${mark} ${label.padEnd(44)} ${actual}${actual === expected ? "" : `  (expected ${expected})`}`);
  if (actual !== expected) ok = false;
}

console.log("Version sync check:\n");
check("Cargo.toml", cargoV, cargoV);
check("packages/npm/package.json", pkgV, cargoV);
for (const [name, ver] of optDeps) {
  check(`optionalDependencies.${name}`, ver, cargoV);
}

if (!ok) {
  console.error("\nVersions drifted. Run `node scripts/bump.mjs <new-version>` to realign.");
  process.exit(1);
}
console.log(`\nAll versions aligned at ${cargoV}.`);

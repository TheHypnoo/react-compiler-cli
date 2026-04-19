#!/usr/bin/env node
// Thin wrapper that forwards argv to the compiled Rust binary resolved via
// the platform-specific optional dependency.

const { spawnSync } = require("node:child_process");
const { resolveBin, missingBinaryMessage } = require("./resolve-bin.js");

const bin = resolveBin();
if (!bin) {
  console.error(missingBinaryMessage());
  process.exit(127);
}

const res = spawnSync(bin, process.argv.slice(2), { stdio: "inherit" });
if (res.error) {
  console.error(res.error.message);
  process.exit(1);
}
process.exit(res.status ?? 0);

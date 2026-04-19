#!/usr/bin/env node
// Build a platform-specific sub-package directory ready for `npm publish`.
// Used by the release workflow — one invocation per (platform, arch) runner.
//
// Inputs (env vars):
//   PKG_SUFFIX  e.g. darwin-arm64 | linux-x64-musl (source of truth for name)
//   PLATFORM    e.g. darwin | linux | win32
//   ARCH        e.g. arm64 | x64
//   LIBC        optional: musl (set only for musl Linux builds)
//   VERSION     e.g. 0.1.0
//   BIN_PATH    path to the freshly-built Rust binary
//   OUT_DIR     where to materialize the sub-package dir
//
// Writes `$OUT_DIR/react-compiler-cli-$PKG_SUFFIX/` containing `bin/` and a
// minimal `package.json`. Prints the directory path on stdout.

import { mkdirSync, copyFileSync, writeFileSync, chmodSync, statSync } from "node:fs";
import { join, resolve } from "node:path";

const required = ["PKG_SUFFIX", "PLATFORM", "ARCH", "VERSION", "BIN_PATH", "OUT_DIR"];
for (const k of required) {
  if (!process.env[k]) {
    console.error(`prepare-platform-pkg: missing env var ${k}`);
    process.exit(1);
  }
}

const { PKG_SUFFIX, PLATFORM, ARCH, LIBC, VERSION, BIN_PATH, OUT_DIR } = process.env;

if (!statSync(BIN_PATH, { throwIfNoEntry: false })) {
  console.error(`prepare-platform-pkg: binary not found at ${BIN_PATH}`);
  process.exit(1);
}

const pkgName = `react-compiler-cli-${PKG_SUFFIX}`;
const pkgDir = resolve(OUT_DIR, pkgName);
const binDir = join(pkgDir, "bin");
mkdirSync(binDir, { recursive: true });

const binName = PLATFORM === "win32" ? "react-compiler-cli.exe" : "react-compiler-cli";
const dest = join(binDir, binName);
copyFileSync(BIN_PATH, dest);
if (PLATFORM !== "win32") chmodSync(dest, 0o755);

const pkgJson = {
  name: pkgName,
  version: VERSION,
  description: `${PKG_SUFFIX} binary for react-compiler-cli.`,
  license: "(MIT OR Apache-2.0)",
  homepage: "https://github.com/TheHypnoo/react-compiler-cli",
  repository: {
    type: "git",
    url: "git+https://github.com/TheHypnoo/react-compiler-cli.git",
  },
  os: [PLATFORM],
  cpu: [ARCH],
  ...(LIBC ? { libc: [LIBC] } : {}),
  files: ["bin/"],
  preferUnplugged: true,
};

writeFileSync(join(pkgDir, "package.json"), JSON.stringify(pkgJson, null, 2) + "\n");
writeFileSync(
  join(pkgDir, "README.md"),
  `# ${pkgName}\n\nPrebuilt binary consumed by [react-compiler-cli](https://www.npmjs.com/package/react-compiler-cli). You are not meant to install this directly — install \`react-compiler-cli\` and npm will pull the right native package automatically.\n`
);

console.log(pkgDir);

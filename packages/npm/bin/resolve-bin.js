// Locates the platform-specific binary. In a published install, the binary
// comes from one of the `optionalDependencies` sub-packages — npm only
// installs the one matching the current os/cpu (and libc, for Linux). In
// local development, a `cargo build --release` drops the binary next to
// this file and that's used instead.

const { existsSync, readFileSync } = require("node:fs");
const { join } = require("node:path");

const SUPPORTED = [
  "darwin-arm64",
  "darwin-x64",
  "linux-x64",
  "linux-arm64",
  "linux-x64-musl",
  "win32-x64",
];

function binName() {
  return process.platform === "win32"
    ? "react-compiler-cli.exe"
    : "react-compiler-cli";
}

// On Linux, detect whether we're on glibc or musl. Reads /proc/self/maps —
// this is what `detect-libc` does in ~10 lines, and avoids a runtime dep.
function detectLinuxLibc() {
  try {
    const maps = readFileSync("/proc/self/maps", "utf8");
    if (/\b(musl|ld-musl)/i.test(maps)) return "musl";
  } catch {
    /* non-linux, or sandboxed — assume glibc */
  }
  return "glibc";
}

function currentSuffix() {
  const { platform, arch } = process;
  if (platform === "linux" && detectLinuxLibc() === "musl") {
    return `${platform}-${arch}-musl`;
  }
  return `${platform}-${arch}`;
}

function resolveBin() {
  const suffix = currentSuffix();
  const pkg = `react-compiler-cli-${suffix}`;
  try {
    return require.resolve(`${pkg}/bin/${binName()}`);
  } catch {
    /* fall through */
  }
  // On Linux glibc systems, the musl binary is typically ABI-compatible
  // when running on newer libc. Don't fall through in reverse: a glibc
  // binary will NOT run on musl (missing dynamic linker).
  const local = join(__dirname, binName());
  if (existsSync(local)) return local;
  return null;
}

function missingBinaryMessage() {
  return [
    `react-compiler-cli: no binary available for ${currentSuffix()}.`,
    `Supported targets: ${SUPPORTED.join(", ")}.`,
    "If you installed with --no-optional or --ignore-optional, rerun without those flags.",
    "If your platform is missing, please open an issue.",
  ].join("\n");
}

module.exports = { resolveBin, missingBinaryMessage, binName };

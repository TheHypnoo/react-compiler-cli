// Programmatic Node API for react-compiler-cli.
//
// Each exported function spawns the compiled Rust binary, captures stdout, and
// returns the parsed JSON report (or raw string, for text/markdown formats).
// stderr is forwarded to the parent process so warnings still surface.
//
// Example:
//   const { scan, ai, doctor, cleanup } = require("react-compiler-cli");
//   const report = await scan("./my-app", { deep: false });
//   console.log(report.summary.byStatus);

const { spawn } = require("node:child_process");
const { resolveBin, missingBinaryMessage } = require("./bin/resolve-bin.js");

function runBin(args, { cwd } = {}) {
  const bin = resolveBin();
  if (!bin) {
    return Promise.reject(new Error(missingBinaryMessage()));
  }
  return new Promise((resolve, reject) => {
    const child = spawn(bin, args, {
      cwd,
      stdio: ["ignore", "pipe", "inherit"],
    });
    const chunks = [];
    child.stdout.on("data", (c) => chunks.push(c));
    child.on("error", reject);
    child.on("close", (code) => {
      const stdout = Buffer.concat(chunks).toString("utf8");
      // Exit code 1 is valid when --fail-on-issues is set: stdout is still
      // a complete JSON report. Only codes >= 2 indicate a hard error.
      if (code != null && code >= 2) {
        reject(new Error(`react-compiler-cli exited with code ${code}`));
        return;
      }
      resolve({ code: code ?? 0, stdout });
    });
  });
}

function pushFlag(args, flag, value) {
  if (value === undefined || value === null || value === false) return;
  if (value === true) {
    args.push(flag);
    return;
  }
  if (Array.isArray(value)) {
    for (const v of value) {
      args.push(flag, String(v));
    }
    return;
  }
  args.push(flag, String(value));
}

function parseJson(stdout, label) {
  try {
    return JSON.parse(stdout);
  } catch (err) {
    throw new Error(
      `react-compiler-cli ${label}: failed to parse JSON output — ${err.message}`,
    );
  }
}

/**
 * Run `react-compiler-cli scan`.
 *
 * @param {string} path  Project or directory to scan.
 * @param {object} [options]
 * @param {"json"|"text"|"markdown"} [options.format="json"]
 *   When "text" or "markdown", the raw string is returned instead of parsed JSON.
 * @param {boolean} [options.deep=false]        Enable `--deep`.
 * @param {boolean} [options.summary=false]     Emit the compact `--summary` payload.
 * @param {boolean} [options.issuesOnly=false]  Drop clean-enabled components.
 * @param {boolean} [options.failOnIssues=false] Exit 1 on issues (still returns report).
 * @param {string[]} [options.include]          Glob patterns (repeatable).
 * @param {string[]} [options.exclude]          Glob patterns (repeatable).
 * @param {string} [options.config]             Explicit compiler config path.
 * @param {string} [options.cwd]                Working directory for the spawn.
 * @returns {Promise<object|string>}
 */
async function scan(path, options = {}) {
  const args = ["scan", path];
  const format = options.format ?? "json";
  pushFlag(args, "--format", format);
  pushFlag(args, "--deep", options.deep);
  pushFlag(args, "--summary", options.summary);
  pushFlag(args, "--issues-only", options.issuesOnly);
  pushFlag(args, "--fail-on-issues", options.failOnIssues);
  pushFlag(args, "--include", options.include);
  pushFlag(args, "--exclude", options.exclude);
  pushFlag(args, "--config", options.config);
  const { stdout } = await runBin(args, { cwd: options.cwd });
  if (format === "json") return parseJson(stdout, "scan");
  return stdout;
}

/**
 * Run `react-compiler-cli ai`. Returns the compact JSON object by default.
 *
 * @param {string} path
 * @param {object} [options]
 * @param {boolean} [options.json=true]      When false, returns the compact markdown form.
 * @param {boolean} [options.deep=false]     Enable `--deep`.
 * @param {number}  [options.maxIssues]      Cap the number of issues reported.
 * @param {string}  [options.config]         Explicit compiler config path.
 * @param {string}  [options.cwd]
 * @returns {Promise<object|string>}
 */
async function ai(path, options = {}) {
  const asJson = options.json !== false;
  const args = ["ai", path];
  if (asJson) args.push("--json");
  pushFlag(args, "--deep", options.deep);
  pushFlag(args, "--max-issues", options.maxIssues);
  pushFlag(args, "--config", options.config);
  const { stdout } = await runBin(args, { cwd: options.cwd });
  return asJson ? parseJson(stdout, "ai") : stdout;
}

/**
 * Run `react-compiler-cli doctor`. Inspects the current working directory, so
 * pass `cwd` to point it at a specific project. Returns the raw text output —
 * `doctor` is not structured JSON.
 *
 * @param {object} [options]
 * @param {string} [options.cwd]
 * @returns {Promise<string>}
 */
async function doctor(options = {}) {
  const { stdout } = await runBin(["doctor"], { cwd: options.cwd });
  return stdout;
}

/**
 * Run `react-compiler-cli cleanup`.
 *
 * By default this is a dry-run — it returns the list of hunks the tool *would*
 * remove. Pass `apply: true` to rewrite files in place.
 *
 * @param {string} path
 * @param {object} [options]
 * @param {boolean} [options.apply=false]
 * @param {boolean} [options.json=true]  When false, returns the text form.
 * @param {string}  [options.config]
 * @param {string}  [options.cwd]
 * @returns {Promise<object|string>}
 */
async function cleanup(path, options = {}) {
  const asJson = options.json !== false;
  const args = ["cleanup", path];
  if (options.apply) args.push("--apply");
  if (asJson) args.push("--json");
  pushFlag(args, "--config", options.config);
  const { stdout } = await runBin(args, { cwd: options.cwd });
  return asJson ? parseJson(stdout, "cleanup") : stdout;
}

/**
 * Absolute path of the resolved platform-specific binary, or `null` if none
 * is installed. Useful for custom spawn setups.
 */
function binaryPath() {
  return resolveBin();
}

module.exports = { scan, ai, doctor, cleanup, binaryPath };

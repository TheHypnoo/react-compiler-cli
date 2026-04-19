#!/usr/bin/env node
// Bridge script invoked by react-compiler-cli in --deep mode.
// Reads a JSON payload from stdin: { "files": ["/abs/path", ...] }
// For each file, runs babel with babel-plugin-react-compiler resolved from the
// cwd's node_modules, and emits { path, components: [{ name, line, compiled, reason }] }
// Output: JSON array written to stdout.

const fs = require("fs");
const path = require("path");
const { createRequire } = require("module");

function loadFromProject(name) {
  const req = createRequire(path.join(process.cwd(), "package.json"));
  return req(name);
}

async function main() {
  let input = "";
  for await (const chunk of process.stdin) input += chunk;
  const { files } = JSON.parse(input || "{}");

  let babel, plugin;
  try {
    babel = loadFromProject("@babel/core");
  } catch {
    babel = require("@babel/core");
  }
  try {
    plugin = loadFromProject("babel-plugin-react-compiler");
  } catch (e) {
    process.stderr.write(
      "babel-plugin-react-compiler not found in project\n"
    );
    process.exit(2);
  }

  const results = [];
  for (const file of files || []) {
    const components = [];
    const code = fs.readFileSync(file, "utf8");
    const isTsx = /\.tsx$/.test(file);
    const isTs = /\.ts$/.test(file);
    const presets = [];
    if (isTsx || isTs) presets.push(["@babel/preset-typescript", { isTSX: true, allExtensions: true }]);

    try {
      await babel.transformAsync(code, {
        filename: file,
        babelrc: false,
        configFile: false,
        presets,
        plugins: [
          [
            plugin.default || plugin,
            {
              logger: {
                logEvent(_filename, event) {
                  if (!event || !event.fnLoc || !event.fnName) return;
                  const line = event.fnLoc.start ? event.fnLoc.start.line : 0;
                  if (event.kind === "CompileSuccess") {
                    components.push({
                      name: event.fnName,
                      line,
                      compiled: true,
                      reason: null,
                    });
                  } else if (
                    event.kind === "CompileError" ||
                    event.kind === "CompileSkip" ||
                    event.kind === "CompileDiagnostic"
                  ) {
                    components.push({
                      name: event.fnName,
                      line,
                      compiled: false,
                      reason: (event.detail && event.detail.reason) || event.kind,
                    });
                  }
                },
              },
            },
          ],
        ],
      });
    } catch (err) {
      process.stderr.write(`warn: ${file}: ${err.message || err}\n`);
    }
    results.push({ path: file, components });
  }

  process.stdout.write(JSON.stringify(results));
}

main().catch((err) => {
  process.stderr.write(String(err && err.stack ? err.stack : err));
  process.exit(1);
});

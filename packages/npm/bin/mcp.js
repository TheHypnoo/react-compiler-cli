#!/usr/bin/env node
// MCP server exposing react-compiler-cli subcommands as tools.
//
// Tools:
//   - scan     → JSON report (summary form by default to keep token usage low)
//   - ai       → compact markdown (ai subcommand)
//   - doctor   → env & project check
//   - cleanup  → suggestions for removing manual useMemo/useCallback

const { spawnSync } = require("node:child_process");

const { Server } = require("@modelcontextprotocol/sdk/server/index.js");
const { StdioServerTransport } = require("@modelcontextprotocol/sdk/server/stdio.js");
const {
  CallToolRequestSchema,
  ListToolsRequestSchema,
} = require("@modelcontextprotocol/sdk/types.js");

const { resolveBin, missingBinaryMessage } = require("./resolve-bin.js");
const bin = resolveBin();

function runCli(args) {
  if (!bin) return { isError: true, text: missingBinaryMessage() };
  const res = spawnSync(bin, args, { encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
  if (res.error) return { isError: true, text: res.error.message };
  const out = (res.stdout || "") + (res.stderr ? `\n[stderr]\n${res.stderr}` : "");
  return { isError: res.status !== 0, text: out };
}

const tools = [
  {
    name: "scan",
    description:
      "Scan a React project and return a JSON report of which components the React Compiler processes. Uses --summary by default to keep the response compact.",
    inputSchema: {
      type: "object",
      properties: {
        path: { type: "string", description: "Project root (absolute path)." },
        summary: { type: "boolean", default: true, description: "Drop per-component details." },
        issuesOnly: { type: "boolean", default: false, description: "Keep only components with opt-out/bail-out/manual-memo." },
        deep: { type: "boolean", default: false, description: "Run babel-plugin-react-compiler to verify bailouts (slower)." },
      },
      required: ["path"],
    },
  },
  {
    name: "ai",
    description:
      "Compact markdown digest of a React project's compiler coverage, optimized for LLM consumption. Use this as the default for quick audits.",
    inputSchema: {
      type: "object",
      properties: {
        path: { type: "string" },
        maxIssues: { type: "integer", default: 50 },
        json: { type: "boolean", default: false },
        deep: { type: "boolean", default: false },
      },
      required: ["path"],
    },
  },
  {
    name: "doctor",
    description: "Check whether the React Compiler is configured in the project and whether --deep mode is available.",
    inputSchema: {
      type: "object",
      properties: {
        path: { type: "string" },
      },
      required: ["path"],
    },
  },
  {
    name: "cleanup",
    description:
      "List useMemo/useCallback call sites that become redundant once React Compiler is active. Set apply=true to rewrite files in place.",
    inputSchema: {
      type: "object",
      properties: {
        path: { type: "string" },
        apply: { type: "boolean", default: false },
        json: { type: "boolean", default: true },
      },
      required: ["path"],
    },
  },
];

const server = new Server(
  { name: "react-compiler-cli", version: "0.1.0" },
  { capabilities: { tools: {} } }
);

server.setRequestHandler(ListToolsRequestSchema, async () => ({ tools }));

server.setRequestHandler(CallToolRequestSchema, async (req) => {
  const name = req.params.name;
  const a = req.params.arguments || {};
  let cliArgs;
  switch (name) {
    case "scan":
      cliArgs = ["scan", a.path, "--format", "json"];
      if (a.summary !== false) cliArgs.push("--summary");
      if (a.issuesOnly) cliArgs.push("--issues-only");
      if (a.deep) cliArgs.push("--deep");
      break;
    case "ai":
      cliArgs = ["ai", a.path];
      if (a.maxIssues) cliArgs.push("--max-issues", String(a.maxIssues));
      if (a.json) cliArgs.push("--json");
      if (a.deep) cliArgs.push("--deep");
      break;
    case "doctor":
      cliArgs = ["doctor"];
      if (a.path) {
        if (!bin) return { content: [{ type: "text", text: missingBinaryMessage() }], isError: true };
        const res = spawnSync(bin, ["doctor"], {
          cwd: a.path, encoding: "utf8", maxBuffer: 16 * 1024 * 1024,
        });
        const out = (res.stdout || "") + (res.stderr ? `\n[stderr]\n${res.stderr}` : "");
        return { content: [{ type: "text", text: out }], isError: res.status !== 0 };
      }
      break;
    case "cleanup":
      cliArgs = ["cleanup", a.path];
      if (a.json !== false) cliArgs.push("--json");
      if (a.apply) cliArgs.push("--apply");
      break;
    default:
      return { content: [{ type: "text", text: `unknown tool: ${name}` }], isError: true };
  }
  const { text, isError } = runCli(cliArgs);
  return { content: [{ type: "text", text }], isError };
});

async function main() {
  const transport = new StdioServerTransport();
  await server.connect(transport);
}

main().catch((err) => {
  console.error(`mcp server fatal: ${err.message}`);
  process.exit(1);
});

# react-compiler-cli

> **See what the React Compiler actually compiles — in milliseconds.**
> A fast, Rust-powered auditor for projects adopting React Compiler. Zero config, monorepo-aware, AI-friendly output, with an MCP server for agents.

```bash
npx react-compiler-cli ai .
```

```
compiler: enabled=true mode=Infer source=vite.config.ts
stats: 301f 397c | enabled=397
issues: 29
  src/features/cart/Cart.tsx:42    CartList     [enabled] useMemo=1 useCallback=2
  src/features/checkout/Pay.tsx:18 PayButton    [enabled] React.memo
  ...
```

One command. Every component. Nothing to set up.

---

## Install

```bash
npm i -g react-compiler-cli
# or:
npx react-compiler-cli ai .
```

Prebuilt binaries ship for `darwin-arm64`, `darwin-x64`, `linux-x64`, `linux-arm64`, `linux-x64-musl` (Alpine), and `win32-x64`. npm picks the right one automatically via `optionalDependencies` — no postinstall compile step, no Rust toolchain required.

## What it does

- **`scan`** — full structured report (JSON / text / Markdown) of every React file & component and whether the compiler processes it.
- **`ai`** — compact digest optimized for LLM input. ~10× smaller than the full report.
- **`doctor`** — verifies compiler config, lists workspaces, checks `--deep` availability.
- **`cleanup`** — suggests (and optionally applies) removal of manual `useMemo` / `useCallback` that the compiler makes redundant.
- **MCP server** — `react-compiler-mcp` binary exposes all four as MCP tools for Claude Desktop, Cursor, and any MCP-capable agent.

## Programmatic API

Import it in a Node script or CI check:

```js
const { scan, ai, cleanup } = require("react-compiler-cli");

const report = await scan("./apps/web", { summary: true });
console.log(report.stats); // { enabled: 152, "opted-out-file": 3, ... }

const digest = await ai("./apps/web"); // compact JSON, LLM-ready
const hunks  = await cleanup("./apps/web"); // dry-run — pass { apply: true } to rewrite
```

All functions spawn the prebuilt binary and return parsed JSON (or the raw
string when you pass `format: "text" | "markdown"`). `binaryPath()` returns
the resolved binary path for custom spawns.

## MCP integration

Point your agent at:

```json
{
  "mcpServers": {
    "react-compiler": {
      "command": "npx",
      "args": ["-y", "react-compiler-mcp"]
    }
  }
}
```

Then ask *“which components in this repo would benefit from removing manual memoization?”* — grounded in your actual code.

## Highlights

- **Orders of magnitude faster** than Babel-based tools for coverage reports. Backed by [`oxc`](https://oxc.rs/) + `rayon`. Run `bench/run.sh` for numbers on your own tree — see [README](https://github.com/TheHypnoo/react-compiler-cli#benchmarks) for the author's reference run.
- **Monorepo-native** — `pnpm-workspace.yaml`, `package.json#workspaces`, mixed per-workspace compiler configs.
- **Detects everything**: Vite / Next / Expo / Babel / SWC configs, `"use memo"` / `"use no memo"` / `"use forget"` directives, `React.memo`, `forwardRef`, annotation mode, and more.
- **`--deep` mode** runs the real `babel-plugin-react-compiler` to confirm bailouts with reasons and spans.

Full documentation and examples: [github.com/TheHypnoo/react-compiler-cli](https://github.com/TheHypnoo/react-compiler-cli).

## License

Licensed under either of [MIT](../../LICENSE-MIT) or [Apache-2.0](../../LICENSE-APACHE) at your option.

© TheHypnoo

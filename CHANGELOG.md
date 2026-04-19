# Changelog

All notable changes to this project are documented here. The format is loosely
based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the
project follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Changed

- License changed from MIT to dual `MIT OR Apache-2.0` — Rust-ecosystem
  convention; Apache-2.0 adds an explicit patent grant. Pick either at your
  option.

### Performance

- Global allocator switched to `mimalloc`.
- File discovery switched to `ignore::WalkBuilder::build_parallel()` so the
  walk and the AST parse overlap across CPU cores.
- Release profile hardened: `lto = "fat"`, `panic = "abort"`.
- Result: `scan --summary` ~8% faster and full `scan` ~18% faster on a
  462-file repo (M1 Pro); release binary ~15% smaller.

### Added

- `rcc` binary alias — `rcc scan .` does the same as
  `react-compiler-cli scan .`, for day-to-day typing.

## [0.1.0] — 2026-04-19

Initial public release.

### Added

- `scan` — parallel static analysis of React projects to classify every
  component as `enabled`, `opted-out-file`, `opted-out-component`,
  `opted-in-component`, `disabled-project`, or (with `--deep`) `bailed-out`.
  Outputs JSON, text, or Markdown.
- `scan --summary` / `scan --issues-only` — compact variants tuned for CI
  gates and AI-agent consumption.
- `scan --deep` — optional verification path that invokes
  `babel-plugin-react-compiler` via Node for bailout-accurate status.
- `ai` — ultra-compact one-screen summary, ideal as LLM context.
- `doctor` — environment check (compiler config, plugin availability,
  workspace layout).
- `cleanup` — flags manual `useMemo` / `useCallback` / `React.memo` usage
  inside components the compiler will already memoize. `--apply` rewrites
  files in place; default is dry-run.
- `--fail-on-issues` for CI integration (exit 1 on opted-out or bailed-out
  components).
- Monorepo workspace discovery: pnpm (`pnpm-workspace.yaml`), npm / yarn / bun
  (`package.json#workspaces` — array or `{packages}` form), Lerna
  (`lerna.json`), Nx legacy (`workspace.json#projects`), and Nx modern
  (every directory with a `project.json`). Each workspace gets its own
  compiler config in the report.
- npm package `react-compiler-cli` — ships the Rust binary via
  `optionalDependencies` per-platform sub-packages (darwin-arm64, darwin-x64,
  linux-x64, linux-arm64, linux-x64-musl, win32-x64). Linux libc is detected
  at runtime from `/proc/self/maps`.
- MCP server `react-compiler-mcp` exposing `scan`, `ai`, `doctor`, and
  `cleanup` tools over stdio, so Claude / Cursor / Continue can query
  compiler coverage without shelling out manually.

[Unreleased]: https://github.com/TheHypnoo/react-compiler-cli/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/TheHypnoo/react-compiler-cli/releases/tag/v0.1.0

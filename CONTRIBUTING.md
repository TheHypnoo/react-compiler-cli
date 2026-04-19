# Contributing

Thanks for your interest. This is a small project, so the setup is
intentionally minimal.

## Prerequisites

- **Rust** 1.82+ (stable) — `rustup toolchain install stable`
- **Node 20+** — only needed for `scan --deep` and the npm packaging scripts
- **git**

## Project layout

```
├── Cargo.toml                 Rust crate root — produces the binary
├── src/                       Rust sources
│   ├── main.rs                CLI entry point + dispatch
│   ├── cli.rs                 clap definitions
│   ├── config/                compiler-config detection (vite, next, babel…)
│   ├── scan/                  file walking + parsing (oxc_parser)
│   ├── detect/                directives / components / memoization
│   ├── report/                JSON / text / markdown serialization
│   ├── workspace.rs           monorepo discovery (pnpm/yarn/lerna/nx)
│   ├── cleanup.rs             manual-memo detection + rewrites
│   ├── ai.rs                  compact AI-friendly output
│   └── doctor.rs              environment check
├── tests/
│   ├── integration.rs         runs the compiled binary against fixtures
│   └── fixtures/              sample React projects per layout
├── packages/npm/              npm wrapper package (ships the binary)
├── scripts/                   version bump / sync checks
├── bench/                     hyperfine benchmark harness
└── .github/workflows/         CI + release
```

## Development loop

```sh
cargo build                    # debug build
cargo test                     # unit + integration tests
cargo clippy --all-targets     # lints (CI runs with -D warnings)
cargo fmt --all                # formatting
cargo run -- scan /path/to/app # try it against a real project
```

For the npm wrapper:

```sh
cd packages/npm
node bin/cli.js scan /path/to/app    # falls back to the debug binary built above
```

## Adding a new workspace layout

1. Drop a minimal fixture under `tests/fixtures/<layout-name>/`.
2. Extend `src/workspace.rs::discover()` (and a parser unit test next to the
   existing `parses_*` tests).
3. Add an integration test in `tests/integration.rs` that scans the fixture
   and asserts the workspaces come out correctly.

## Releasing

### One-time setup

Before the first release, configure the repo:

1. **`NPM_TOKEN` secret** — create an **Automation** token at
   <https://www.npmjs.com/settings/{user}/tokens> (granular, publish scope
   covering `react-compiler-cli` and its `react-compiler-cli-*` platform
   sub-packages). Add it under **Settings → Secrets and variables → Actions →
   New repository secret** with the exact name `NPM_TOKEN`.

2. **Branch protection on `main`** — **Settings → Branches → Add rule**:
   - Require a pull request before merging (1 approval, dismiss stale reviews).
   - Require status checks to pass: `cargo fmt`, `cargo clippy`, `cargo test`,
     `cargo audit`, `node checks`, `versions in sync`.
   - Require branches to be up to date before merging.
   - Do NOT allow force pushes.

3. **Pre-release smoke test** — from a clean checkout:

   ```sh
   cargo build --release
   cd packages/npm
   npm pack                                # produces react-compiler-cli-X.Y.Z.tgz
   mkdir /tmp/rcc-smoke && cd /tmp/rcc-smoke
   npm init -y
   npm i /abs/path/to/react-compiler-cli-X.Y.Z.tgz
   npx react-compiler-cli --help
   ```

   For musl: `docker run --rm -v $PWD:/w -w /w node:20-alpine sh -c "npm i react-compiler-cli && npx react-compiler-cli --help"`.

   You can also publish behind a dist-tag first to validate the real registry
   path:

   ```sh
   npm publish --tag next         # install later with `npm i react-compiler-cli@next`
   # verified? promote with:
   npm dist-tag add react-compiler-cli@X.Y.Z latest
   ```

### Normal release

1. Bump the version atomically (Cargo.toml, npm package, optionalDependencies):

   ```sh
   node scripts/bump.mjs 0.2.0
   cargo check                 # refresh Cargo.lock
   ```

2. Commit and tag:

   ```sh
   git commit -am "release: v0.2.0"
   git tag v0.2.0
   git push && git push --tags
   ```

3. The tag push triggers `.github/workflows/release.yml`, which builds
   per-platform binaries, publishes the `react-compiler-cli-<os>-<arch>`
   sub-packages, then publishes the main `react-compiler-cli` package with
   npm provenance.

CI enforces that every version marker agrees (`scripts/check-versions.mjs`).

## Benchmarking

`bench/run.sh` compares this CLI against the reference
`react-compiler-marker`. Install `hyperfine` (`brew install hyperfine`), point
the script at a real React repo, and commit the results to the README only if
you reran them yourself — do not copy numbers from someone else's machine.

## Code style

- Keep Rust modules small and focused; prefer adding a new file over growing
  an existing one past ~300 lines.
- No comments that explain *what* the code does — the names carry that. Only
  comment non-obvious *why*.
- Don't add dependencies for one-liners. `detect-libc` was replaced by ~10
  lines of `/proc/self/maps` parsing for exactly this reason.

## Bug reports

Include: OS + arch, Node version (if using the npm package), a minimal repro
(public repo or a small tarball), and the full command you ran. Attach the
JSON output if the bug is in the report itself.

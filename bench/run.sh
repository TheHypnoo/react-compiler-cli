#!/usr/bin/env bash
# Benchmark react-compiler-cli against a target project.
# Optionally compares against react-compiler-marker (the Node reference CLI)
# if it's installed in the target project's node_modules.
#
# Usage:
#   bench/run.sh <path-to-react-project> [runs]
#
# Uses hyperfine when available; falls back to a portable timing loop.
set -euo pipefail

TARGET="${1:?usage: bench/run.sh <path-to-react-project> [runs]}"
RUNS="${2:-5}"

if [[ ! -d "$TARGET" ]]; then
  echo "error: $TARGET is not a directory" >&2
  exit 1
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

echo "Building release binary..."
(cd "$ROOT" && cargo build --release --quiet)
BIN="$ROOT/target/release/react-compiler-cli"

echo
echo "Target:  $TARGET"
echo "Runs:    $RUNS"
FILES=$(find "$TARGET" -type f \( -name '*.js' -o -name '*.jsx' -o -name '*.ts' -o -name '*.tsx' \) \
  -not -path '*/node_modules/*' -not -path '*/dist/*' -not -path '*/build/*' -not -path '*/.next/*' | wc -l | tr -d ' ')
echo "Files:   $FILES (JS/TS/JSX/TSX outside node_modules)"
echo

REF_CLI=""
if [[ -x "$TARGET/node_modules/.bin/react-compiler-marker" ]]; then
  REF_CLI="$TARGET/node_modules/.bin/react-compiler-marker"
  echo "Reference CLI: $REF_CLI"
else
  echo "Reference CLI: not installed (skip comparison)"
  echo "  Install in target project with:"
  echo "    npm i -D react-compiler-marker"
fi
echo

if command -v hyperfine >/dev/null 2>&1; then
  echo "=== hyperfine ==="
  if [[ -n "$REF_CLI" ]]; then
    # -i because the reference CLI exits non-zero on bailouts, not on failure.
    hyperfine --warmup 1 --runs "$RUNS" -i \
      --command-name "react-compiler-cli scan --summary" \
      "$BIN scan $TARGET --format json --summary > /dev/null" \
      --command-name "react-compiler-cli scan --deep" \
      "$BIN scan $TARGET --format json --summary --deep > /dev/null" \
      --command-name "react-compiler-marker (ref)" \
      "$REF_CLI $TARGET --format json > /dev/null"
  else
    hyperfine --warmup 1 --runs "$RUNS" \
      --command-name "react-compiler-cli scan --summary" \
      "$BIN scan $TARGET --format json --summary > /dev/null"
  fi
else
  echo "=== portable timing (hyperfine not installed) ==="
  timed() {
    local name="$1"; shift
    local total=0
    for i in $(seq 1 "$RUNS"); do
      local t
      t=$( { time "$@" > /dev/null 2>&1; } 2>&1 | awk '/real/{print $2}' )
      echo "  run $i: $t"
    done
  }
  echo "react-compiler-cli:"
  timed "ours" "$BIN" scan "$TARGET" --format json
  if [[ -n "$REF_CLI" ]]; then
    echo "react-compiler-marker:"
    timed "ref" "$REF_CLI" "$TARGET"
  fi
fi

echo
echo "=== output size comparison ==="
printf "  scan --format json:  %8d bytes\n" "$("$BIN" scan "$TARGET" --format json | wc -c | tr -d ' ')"
printf "  scan --summary:      %8d bytes\n" "$("$BIN" scan "$TARGET" --summary | wc -c | tr -d ' ')"
printf "  ai (markdown):       %8d bytes\n" "$("$BIN" ai "$TARGET" | wc -c | tr -d ' ')"
printf "  ai --json:           %8d bytes\n" "$("$BIN" ai "$TARGET" --json | wc -c | tr -d ' ')"

#!/usr/bin/env bash
# Runs the checks that CI runs, across Rust, Python, and JavaScript/WebAssembly.
#
#   scripts/test.sh                  every stage (lint, rust, python, js, guides)
#   scripts/test.sh lint rust        only the stages named: lint, rust, python, js, guides
#
# Every stage runs even when an earlier one fails, and a timed summary is printed at the end.
# The exit status is non-zero if any stage failed.
#
# The Python stage installs the package into a virtual environment in .venv, created on first
# use with Python 3.11 or later. Set PYTHON to choose the interpreter (default: python3).

set -uo pipefail
cd "$(dirname "$0")/.." || exit 1
root=$(pwd)

# Ensure cargo binaries and NVM Node 22+ are discoverable even from IDE Run buttons.
if [ -d "$HOME/.cargo/bin" ]; then
  export PATH="$HOME/.cargo/bin:$PATH"
fi
if ! command -v node >/dev/null 2>&1 || ! node -e 'process.exit(Number(process.versions.node.split(".")[0]) < 22 ? 1 : 0)' 2>/dev/null; then
  for nvm_bin in "$HOME"/.nvm/versions/node/v2[2-9]*/bin "$HOME"/.nvm/versions/node/v[3-9][0-9]*/bin; do
    if [ -x "$nvm_bin/node" ]; then
      export PATH="$nvm_bin:$PATH"
      break
    fi
  done
fi

if [ $# -eq 0 ]; then
  stages=(lint rust python js guides)
else
  stages=("$@")
fi

for stage in "${stages[@]}"; do
  case $stage in
    lint | rust | python | js | guides) ;;
    *)
      printf 'unknown stage: %s (expected: lint, rust, python, js, guides)\n' "$stage" >&2
      exit 2
      ;;
  esac
done

results=()
failed=0

run() {
  printf '\n\033[1m$ %s\033[0m\n' "$*"
  if ! "$@"; then
    stage_ok=0
    return 1
  fi
}

missing() {
  printf '\n\033[31mmissing:\033[0m %s\n' "$1"
  stage_ok=0
}

venv_python() {
  if [ ! -x .venv/bin/python ]; then
    local python=${PYTHON:-python3}
    if ! "$python" -c 'import sys; sys.exit(sys.version_info < (3, 11))' 2>/dev/null; then
      missing "Python 3.11 or later (set PYTHON to its path)"
      return 1
    fi
    "$python" -m venv .venv || return 1
  fi
  if ! .venv/bin/python -c 'import pytest, jsonschema' 2>/dev/null || [ ! -x .venv/bin/maturin ]; then
    .venv/bin/python -m pip install --quiet --disable-pip-version-check maturin pytest jsonschema
  fi
}

stage_lint() {
  venv_python || return
  run cargo fmt --all --check
  run cargo clippy --workspace --exclude stratyx-py --all-targets --all-features -- -D warnings
  run cargo clippy -p stratyx --target wasm32-unknown-unknown --no-default-features -- -D warnings
  run cargo clippy -p stratyx-wasm --target wasm32-unknown-unknown -- -D warnings
  run cargo run --quiet -p stratyx-codegen -- --check
  run .venv/bin/python scripts/generate_types.py --check
  run .venv/bin/python scripts/reference_docs.py --check
  for ex in l3_market_making execution_and_sor alpha_tournament options_and_defi_mm tca_and_markouts live_paper_oems custom_strategies; do
    STRATYX_NO_BROWSER=1 run cargo run --quiet -p stratyx --example "$ex" >/dev/null
  done
}

stage_rust() {
  run cargo test --workspace --exclude stratyx-py --all-features
  run cargo test -p stratyx --no-default-features
  RUSTDOCFLAGS="-D warnings" run cargo doc --workspace --no-deps --exclude stratyx-py --all-features
}

stage_python() {
  venv_python || return
  (cd bindings/python && VIRTUAL_ENV="$root/.venv" PATH="$root/.venv/bin:$PATH" \
    run maturin develop --release --quiet) || stage_ok=0
  STRATYX_NO_BROWSER=1 run .venv/bin/python -m pytest --quiet bindings/python/tests
}

stage_js() {
  local wanted
  wanted=$(awk '/^name = "wasm-bindgen"$/ { getline; gsub(/version = |"/, ""); print }' Cargo.lock)
  if ! rustup target list --installed 2>/dev/null | grep -q '^wasm32-unknown-unknown$'; then
    missing "the WebAssembly target: rustup target add wasm32-unknown-unknown"
    return
  fi
  if [ "$(wasm-bindgen --version 2>/dev/null)" != "wasm-bindgen $wanted" ]; then
    missing "wasm-bindgen $wanted: cargo install wasm-bindgen-cli --version $wanted --locked"
    return
  fi
  if ! node -e 'process.exit(Number(process.versions.node.split(".")[0]) < 22 ? 1 : 0)' 2>/dev/null; then
    missing "Node 22 or later"
    return
  fi
  run bash bindings/wasm/build.sh
  local size
  size=$(gzip -9 -c bindings/wasm/pkg/stratyx_bg.wasm | wc -c | tr -d ' ')
  echo "The engine is $size bytes gzipped (budget 2.5 MiB)"
  run test "$size" -le 2621440
  STRATYX_NO_BROWSER=1 run node --test bindings/wasm/test/*.test.mjs
  if [ -x "$root/../SigmaField/node_modules/.bin/tsc" ]; then
    run "$root/../SigmaField/node_modules/.bin/tsc" -p bindings/wasm/test
  elif [ -x "$root/../TenorQuant/node_modules/.bin/tsc" ]; then
    run "$root/../TenorQuant/node_modules/.bin/tsc" -p bindings/wasm/test
  else
    run npx --yes -p typescript@5.9.3 tsc -p bindings/wasm/test
  fi
}

stage_guides() {
  venv_python || return
  run .venv/bin/python scripts/guides.py --python "$root/.venv/bin/python"
}

for stage in "${stages[@]}"; do
  printf '\n\033[1;34m== %s ==\033[0m\n' "$stage"
  stage_ok=1
  start=$(date +%s)
  case "$stage" in
    lint) stage_lint ;;
    rust) stage_rust ;;
    python) stage_python ;;
    js) stage_js ;;
    guides) stage_guides ;;
  esac
  seconds=$(($(date +%s) - start))
  if [ "$stage_ok" -eq 1 ]; then
    results+=("$(printf '\033[32mpass\033[0m  %-7s %4ss' "$stage" "$seconds")")
  else
    results+=("$(printf '\033[31mFAIL\033[0m  %-7s %4ss' "$stage" "$seconds")")
    failed=1
  fi
done

printf '\n\033[1mSummary\033[0m\n'
printf '  %s\n' "${results[@]}"
exit "$failed"

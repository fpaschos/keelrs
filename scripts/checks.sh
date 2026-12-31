#!/usr/bin/env bash
# Run the checks (fmt, clippy, test, deny) in both workspaces.
#   usage: scripts/checks.sh [--if-changed]
# --if-changed: the quick check before a commit, with no tests. It is skipped
# when no Rust-relevant file differs from HEAD (staged or not). Without it, the
# test of .githooks/pre-commit runs too. fmt runs first: when it fails, the slow
# checks are skipped. Exits 1 with the failed checks and the last 80 lines of
# output.

set -uo pipefail

cd "$(git rev-parse --show-toplevel)" || exit 1

relevant='(\.rs|Cargo\.(toml|lock)|deny\.toml|rust-toolchain\.toml|rustfmt\.toml|\.clippy\.toml)$'
if [[ ${1:-} == --if-changed ]] && ! git diff HEAD --name-only | grep -Eq "$relevant"; then
  exit 0
fi

export CARGO_TERM_COLOR=never
manifests=(Cargo.toml examples/Cargo.toml)
failed=()
log=$(mktemp)
trap 'rm -f "$log"' EXIT

run() {
  local label=$1; shift
  "$@" >>"$log" 2>&1 || failed+=("$label")
}

[[ ${1:-} == --if-changed ]] || run "pre-commit hook" .githooks/test-pre-commit.sh
for m in "${manifests[@]}"; do
  run "$m: fmt" cargo fmt --all --check --manifest-path "$m" -- --color never
done
if ((${#failed[@]} == 0)); then
  for m in "${manifests[@]}"; do
    run "$m: clippy" cargo clippy --locked --workspace --all-targets --all-features --manifest-path "$m" -- -D warnings
    [[ ${1:-} == --if-changed ]] || run "$m: test" cargo test --locked --workspace --manifest-path "$m"
    if command -v cargo-deny &>/dev/null; then
      run "$m: deny" cargo deny --manifest-path "$m" --offline check
    else
      echo "checks.sh: cargo-deny not found, skipping deny ($m)" >&2
    fi
  done
fi

((${#failed[@]} == 0)) && exit 0

echo "Checks failed: ${failed[*]}"
if grep -q 'lock file .* needs to be updated but --locked was passed' "$log"; then
  echo "examples/Cargo.lock is stale: run 'cargo update --manifest-path examples/Cargo.toml -p keelrs', stage it, commit again."
fi
echo "--- output (last 80 lines) ---"
tail -n 80 "$log"
exit 1

#!/usr/bin/env bash
# Fuzzes everything that reads untrusted input without a database (Q4, D-167).
# Usage: scripts/fuzz.sh [seconds for each target, 60 when not given]
#
# It needs cargo-fuzz (`cargo install cargo-fuzz --version 0.13.2 --locked`)
# and the nightly compiler named below, which is used for nothing else. A
# crash stops it with the input in fuzz/artifacts/: make it an ordinary test
# before fixing the cause.
set -euo pipefail
cd "$(dirname "$0")/.."

nightly="${FUZZ_TOOLCHAIN:-nightly-2026-12-21}"
seconds="${1:-60}"

rustup toolchain list | grep -q "^$nightly" || rustup toolchain install "$nightly" --profile minimal

# Named, because the cargo-fuzz that is downloaded ready-made builds for its
# own kind of machine (musl) otherwise, where nothing can be fuzzed.
machine="$(rustc +"$nightly" -vV | sed -n 's/^host: //p')"

for target in $(cargo +"$nightly" fuzz list); do
  echo "==> $target for $seconds seconds"
  mkdir -p "fuzz/corpus/$target"
  # What it finds of interest goes in the first folder; the seeds stay as
  # they are.
  cargo +"$nightly" fuzz run --target "$machine" "$target" "fuzz/corpus/$target" "fuzz/seeds/$target" -- \
    -max_total_time="$seconds" -max_len=20000 -timeout=10 -print_final_stats=1
done
echo "Every target ran without a crash."

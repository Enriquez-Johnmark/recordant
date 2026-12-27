#!/usr/bin/env bash
# Reads the pages of the OCR benchmark with the app's own reader, looks for
# each with the app's own Search, and writes the scores (W4.8, D-050).
# docs/planning/OCR-BENCHMARK.md says how to gather the pages.
#
# Needs what the tests need: PostgreSQL, scripts/storage-server.py, and the
# images of scripts/tools-image.sh. The pages go into a test database and the
# local storage, and stay on this machine.
#
# Usage: scripts/benchmark.sh <folder> <report.md>
set -euo pipefail
if [[ $# -ne 2 || ! -f "$1/pages.csv" || ! -f "$1/searches.csv" ]]; then
  echo "usage: scripts/benchmark.sh <folder with pages.csv and searches.csv> <report.md>" >&2
  exit 2
fi
BENCHMARK="$(realpath "$1")"
BENCHMARK_REPORT="$(realpath -m "$2")"
export BENCHMARK BENCHMARK_REPORT REQUIRE_STORAGE=1 REQUIRE_TOOLS=1
cd "$(dirname "$0")/.."
cargo test --locked --quiet --test benchmark -- pages_are_read_and_found_again
echo "the scores are in $BENCHMARK_REPORT"

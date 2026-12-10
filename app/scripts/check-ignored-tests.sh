#!/usr/bin/env bash
# Fails when a Rust test is switched off without a written reason
# (ROADMAP §2 rule 16: nothing skips silently).
#
#   #[ignore]                       refused: no reason
#   #[ignore = "why, and the issue"] allowed, and listed so it stays visible
#
# Run from anywhere; it checks src/ and tests/ of the app.
set -euo pipefail
cd "$(dirname "$0")/.."

status=0

bare=$(grep -rnE '#\[ignore\]|#\[ignore\(' src tests --include='*.rs' || true)
if [[ -n "$bare" ]]; then
  echo "Tests switched off without a reason. Write #[ignore = \"why, and the issue to remove it\"]:" >&2
  echo "$bare" >&2
  status=1
fi

reasoned=$(grep -rnE '#\[ignore *= *"' src tests --include='*.rs' || true)
if [[ -n "$reasoned" ]]; then
  echo "Ignored tests (with reasons):"
  echo "$reasoned"
else
  echo "No ignored tests."
fi

exit $status

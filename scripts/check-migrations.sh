#!/usr/bin/env bash
# Lints the migrations with squawk: what would lock a busy table, wait for
# ever behind another lock or break the version of the app still running
# (Q5, D-174). One that has to stay is allowed where it stands, with its
# reason: -- squawk-ignore <rule>
#
# Needs squawk: python -m pip install "squawk-cli==2.75.0"
set -euo pipefail
cd "$(dirname "$0")/.."

# These ran on empty databases only, and a migration is never edited.
last_unchecked=0042
last_unchecked_rust=2026_12_22_000015

# These were on main before anyone saw what squawk says of them, so what is
# allowed is named here, for that file alone: they swap the check on `alerts`,
# which holds a handful of rows, or make an empty table, and each gives up
# after 5 seconds of waiting for a lock. A new migration sets both time limits
# and says why where it stands.
swaps_a_check=ban-drop-constraint,constraint-missing-not-valid
declare -A allowed=(
  [0053_fixity_checks.sql]="$swaps_a_check"
  [0054_activity_log_alerts.sql]="$swaps_a_check,require-statement-timeout"
  [0055_security_log_copy.sql]="$swaps_a_check,require-statement-timeout"
  [0056_deletion_ledger.sql]="$swaps_a_check,require-statement-timeout"
)

files=()
for file in database/sql/*.sql; do
  name="${file##*/}"
  if [[ "$name" > "$last_unchecked~" ]]; then files+=("$file"); fi
done
[[ ${#files[@]} -gt 0 ]] || { echo "no migration was found to check" >&2; exit 1; }

# SQL written anywhere else would not be checked. A long name puts the
# include on two lines, so spaces and line ends are left out of the search.
for file in database/migrations/*.rs; do
  name="${file##*/}"
  if [[ "$name" > "$last_unchecked_rust~" ]] && ! tr -d '[:space:]' <"$file" | grep -qF 'include_str!("../sql/'; then
    echo "$file: put its SQL in database/sql/, where it is checked" >&2
    exit 1
  fi
done

failed=0
rest=()
for file in "${files[@]}"; do
  rules="${allowed[${file##*/}]:-}"
  if [[ -z "$rules" ]]; then
    rest+=("$file")
  else
    # What is named here replaces the list in .squawk.toml, so that is first.
    squawk --exclude "prefer-text-field,$rules" "$file" || failed=1
  fi
done
squawk "${rest[@]}" || failed=1
[[ $failed -eq 0 ]] || exit 1
echo "${#files[@]} migrations checked."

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

squawk "${files[@]}"
echo "${#files[@]} migrations checked."

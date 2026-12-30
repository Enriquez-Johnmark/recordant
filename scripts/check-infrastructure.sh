#!/usr/bin/env bash
# Our AWS set-up (W7.7, D-209): that it is well formed, and that on a
# stand-in for AWS it makes what we decided (scripts/infrastructure-stand-in.py).
# GitHub runs it when something in infrastructure/ changes; it takes some ten
# minutes, so scripts/check.sh leaves it out.
#
# Usage: scripts/check-infrastructure.sh [staging|production ...]
#        with OpenTofu as `tofu` or in $TOFU, and moto[server] installed
set -euo pipefail
cd "$(dirname "$0")/.."
tofu="${TOFU:-tofu}"

"$tofu" fmt -check -recursive infrastructure
for part in backup site; do
  data="$(mktemp -d)"
  TF_DATA_DIR="$data" "$tofu" -chdir="infrastructure/$part" init -backend=false -input=false -lockfile=readonly > /dev/null
  TF_DATA_DIR="$data" "$tofu" -chdir="infrastructure/$part" validate
  rm -rf "$data"
done
for script in infrastructure/server/*.sh; do bash -n "$script"; done
python3 scripts/restore-check-try.py

[[ $# -gt 0 ]] || set -- staging production
for environment in "$@"; do
  echo "-- $environment"
  python3 scripts/infrastructure-stand-in.py "$environment"
done

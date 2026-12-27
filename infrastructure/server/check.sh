#!/usr/bin/env bash
# Whether this release may start with these settings (Q6, D-177): the app
# itself names each one that is not safe, and looks whether its database login
# could see past a company.
#
# Usage: check.sh web|worker <file of settings>, from the release's folder
set -euo pipefail
as=()
[[ "$1" != worker ]] || as=(--worker)
for ask in production:check db:check-login; do
  systemd-run --quiet --pipe --wait --collect --property=User=recordant \
    --property=EnvironmentFile="$2" --property=WorkingDirectory="$PWD" "$PWD/recordant" "$ask" "${as[@]}"
done

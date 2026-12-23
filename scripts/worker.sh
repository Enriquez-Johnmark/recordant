#!/usr/bin/env bash
# Runs the scan worker on this machine as it runs on a server of its own
# (W3.5, D-189): with the settings of .env.worker and nothing of .env, which
# has the web server's secrets. The app reads .env from the folder it is
# started in, so this one starts it elsewhere.
#
# Usage: scripts/worker.sh                      check files as they come
#        scripts/worker.sh production:check --worker   or another command
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
app="${RECORDANT:-$root/target/debug/recordant}"
[[ -f "$root/.env.worker" ]] || { echo "worker: no .env.worker (cp .env.worker.example .env.worker)" >&2; exit 1; }
[[ -x "$app" ]] || { echo "worker: build the app first: cargo build --locked" >&2; exit 1; }
[[ $# -gt 0 ]] || set -- queue:work --queue=scan
exec env -i PATH="$PATH" HOME="$HOME" bash -c \
  'set -a; . "$1"; set +a; cd /; app="$2"; shift 2; exec "$app" "$@"' worker "$root/.env.worker" "$app" "$@"

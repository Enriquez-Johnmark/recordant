#!/usr/bin/env bash
# Runs the browser flows of tests/browser/ (ROADMAP Q7, D-171), each on a
# fresh database with the demo data, our web server and the scan worker, and
# fails if any of them does. A new *-flow.cjs runs with no change here.
#
# EMPTIES the local database of .env each time. Needs PostgreSQL, psql, an
# S3-compatible server on 127.0.0.1:9000 with the buckets of
# scripts/s3-setup.py, .env, .env.worker, a built front end and a built app.
#
# Usage: scripts/browser-flows.sh            every flow
#        scripts/browser-flows.sh inbox ...  only those
#        FLOWS_DIR=/tmp/x                    where screenshots and logs go
#        BROWSER=firefox                     or webkit; Chromium when not given
#        AFTER_FLOW=command                  run after each flow, before its app stops
set -euo pipefail
cd "$(dirname "$0")/.."

app=./target/debug/recordant
password="correct horse battery"
staff=ops@recordant.test
out="${FLOWS_DIR:-$(mktemp -d)}"
mkdir -p "$out"

setting() { sed -n "s/^$1=//p" .env | tail -1; }
stop() { echo "browser-flows: $1" >&2; exit 1; }

db="$(setting DATABASE_URL)"
[[ "$db" =~ @(127\.0\.0\.1|localhost)[:/] ]] || stop "DATABASE_URL is not a database on this machine, and these checks empty it"
[[ "$(setting APP_ENV)" == local ]] || stop "APP_ENV is not local, and these checks empty the database"
export DATABASE_URL="$db"
[[ -x "$app" ]] || stop "build the app first: cargo build --locked"
[[ -f public/build/manifest.json ]] || stop "build the front end first: npx vite build"
[[ -f .env.worker ]] || stop "no .env.worker (cp .env.worker.example .env.worker)"
[[ ! -e public/hot ]] || stop "stop the Vite development server first: its pages run without our content policy"
listens() { (exec 3<>"/dev/tcp/127.0.0.1/$1") 2>/dev/null; }
listens 9000 || stop "no S3-compatible server on 127.0.0.1:9000"
if listens 8000; then stop "something already runs on port 8000"; fi

hash="$(node -e "console.log(require('bcryptjs').hashSync(process.argv[1], 10))" "$password")"

web="" worker=""
end() {
  for program in $web $worker; do kill "$program" 2>/dev/null || true; wait "$program" 2>/dev/null || true; done
  web="" worker=""
}
trap end EXIT

# The accounts a flow starts from: our staff account, and the demo company
# except where the flow is about a console with no company yet.
prepare() {
  "$app" migrate:fresh &&
    { [[ "$1" == console ]] || psql -q "$db" -v ON_ERROR_STOP=1 -v password_hash="$hash" -f scripts/demo-seed.sql; } &&
    "$app" staff:create "$staff" "Maria Santos" &&
    psql -q "$db" -v ON_ERROR_STOP=1 -c "UPDATE users SET password = '$hash', email_verified_at = now() WHERE email = '$staff'"
}

start() {
  "$app" serve > "$out/$1-web.log" 2>&1 & web=$!
  (set -a; . ./.env.worker; set +a; exec "$app" queue:work --queue=scan) > "$out/$1-worker.log" 2>&1 & worker=$!
  for _ in $(seq 120); do
    if curl -sfo /dev/null http://127.0.0.1:8000/login; then return; fi
    sleep 0.25
  done
  echo "the web server did not start" >&2
  return 1
}

run() {
  # Playwright's own log says how the browser ended, which tells a browser
  # that crashed from a page that failed.
  prepare "$1" && start "$1" && DEBUG=pw:browser DEBUG_FILE="$out/$1-browser.log" \
    timeout --kill-after=10 300 node "tests/browser/$1-flow.cjs" "$out/$1" &&
    ${AFTER_FLOW:-true} "$1"
}

flows=("$@")
if [[ ${#flows[@]} -eq 0 ]]; then
  for file in tests/browser/*-flow.cjs; do flow="${file##*/}"; flows+=("${flow%-flow.cjs}"); done
fi

# Flows that need what only Chromium has: its made-up passkey device.
chromium_only=(passkey)
browser="${BROWSER:-chromium}"

failed=()
for flow in "${flows[@]}"; do
  [[ -f "tests/browser/$flow-flow.cjs" ]] || stop "no flow called $flow"
  if [[ "$browser" != chromium && " ${chromium_only[*]} " == *" $flow "* ]]; then
    echo "left out in $browser: $flow"
    continue
  fi
  SECONDS=0
  # A flow that ends without closing its browser was never asked
  # for its errors (tests/browser/support/browser.cjs), so it has not passed.
  if run "$flow" > "$out/$flow.log" 2>&1 && grep -q "^ok: no error in the browser's console" "$out/$flow.log"; then
    echo "ok: $flow (${SECONDS}s)"
  else
    echo "FAILED: $flow (${SECONDS}s)"
    failed+=("$flow")
    tail -n 40 "$out/$flow.log"
    echo "-- the web server's last lines"
    tail -n 15 "$out/$flow-web.log" 2>/dev/null || true
    echo "-- the browser's last lines"
    tail -n 15 "$out/$flow-browser.log" 2>/dev/null | cut -c1-300 || true
  fi
  end
done

echo "screenshots and logs in $out"
[[ ${#failed[@]} -eq 0 ]] || stop "${#failed[@]} of ${#flows[@]} failed: ${failed[*]}"

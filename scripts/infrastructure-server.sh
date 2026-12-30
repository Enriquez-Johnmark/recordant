#!/usr/bin/env bash
# Sets this computer up as one of our servers, as AWS would (W7.7, D-209),
# and looks at what it became. It changes the computer for good: it is for a
# new machine of GitHub's with Ubuntu 24.04, which is thrown away afterwards.
# The stand-in for AWS has the release and the settings, and the database is
# this computer's own, with a certificate of an authority made up here.
#
# Usage: scripts/infrastructure-server.sh web|worker
#        with target/debug/recordant and public/build there, and moto installed
set -euo pipefail
cd "$(dirname "$0")/.."
server="${1:?web or worker}"
[[ "${GITHUB_ACTIONS:-}" == true ]] || { echo "This is for a machine of GitHub's: it changes the computer for good." >&2; exit 1; }

work="$(mktemp -d)"
chmod 755 "$work"
ok() { echo "ok: $1"; }
wrong() { echo "NOT SO: $1" >&2; exit 1; }
as_app() { sudo -u recordant "$@"; }

# GitHub gives every user of its machine the runtime folder of its own, which
# no server has; the worker's programs would look for podman's things there.
sudo sed -i '/^XDG_/d' /etc/environment

echo "-- a database whose certificate is signed by an authority of its own"
host=db.recordant.test
echo "127.0.0.1 $host" | sudo tee -a /etc/hosts > /dev/null
openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj "/CN=An authority" -keyout "$work/ca.key" -out "$work/ca.pem" 2> /dev/null
openssl req -newkey rsa:2048 -nodes -subj "/CN=$host" -keyout "$work/db.key" -out "$work/db.csr" 2> /dev/null
openssl x509 -req -in "$work/db.csr" -CA "$work/ca.pem" -CAkey "$work/ca.key" -CAcreateserial -days 2 \
  -extfile <(echo "subjectAltName=DNS:$host") -out "$work/db.pem" 2> /dev/null
command -v pg_ctlcluster > /dev/null || { sudo apt-get update -q && sudo apt-get install -qy postgresql-16; }
sudo systemctl start postgresql@16-main
sudo install -o postgres -g postgres -m 600 "$work/db.key" "$work/db.pem" /etc/postgresql/16/main/
sudo -u postgres psql -q -c "ALTER SYSTEM SET port = 5432" -c "ALTER SYSTEM SET ssl = on" -c "ALTER SYSTEM SET ssl_cert_file = '/etc/postgresql/16/main/db.pem'" \
  -c "ALTER SYSTEM SET ssl_key_file = '/etc/postgresql/16/main/db.key'" -c "ALTER SYSTEM SET log_parameter_max_length = 0" \
  -c "ALTER SYSTEM SET log_parameter_max_length_on_error = 0" -c "CREATE ROLE administrator LOGIN SUPERUSER PASSWORD 'administrator'"
sudo systemctl restart postgresql@16-main

echo "-- the stand-in for AWS, with our release and settings"
export AWS_ENDPOINT_URL=http://127.0.0.1:5000 AWS_ACCESS_KEY_ID=x AWS_SECRET_ACCESS_KEY=x AWS_DEFAULT_REGION=ap-southeast-1
python3 -c "from moto.server import main; main()" -p 5000 > "$work/moto.log" 2>&1 &
for _ in $(seq 60); do ! curl -so /dev/null http://127.0.0.1:5000 || break; sleep 0.5; done
cp "$work/ca.pem" infrastructure/server/database-ca.pem
python3 scripts/infrastructure-server.py prepare "$server" "$host"

echo "-- its first start"
sudo mkdir -p /etc/recordant
printf 'SERVER=%s\nREGION=ap-southeast-1\nSETTINGS=/recordant/staging/%s\nRELEASES=releases\n' "$server" "$server" |
  sudo tee /etc/recordant/server > /dev/null
update() {
  sudo env AWS_ENDPOINT_URL="$AWS_ENDPOINT_URL" AWS_ACCESS_KEY_ID=x AWS_SECRET_ACCESS_KEY=x \
    "PYTHONPATH=$(python3 -c 'import site; print(":".join(site.getsitepackages()))')" "$(command -v python3)" infrastructure/server/update.py
}
update

echo "-- what it became"
running="$(readlink /opt/recordant/current)"
[[ "$(sudo stat -c '%U %G %a' /etc/recordant/settings)" == "root recordant 640" ]] || wrong "only the app reads the settings"
! sudo -u nobody cat /etc/recordant/settings 2> /dev/null || wrong "nobody else reads the settings"
ok "only the app reads its settings"
! as_app touch "$running/recordant" 2> /dev/null && ! as_app touch "$running/new" 2> /dev/null || { namei -l "$running/recordant"; wrong "the app cannot change itself"; }
ok "the app cannot change itself"

if [[ "$server" == web ]]; then
  [[ "$(curl -s -o /dev/null -w '%{http_code}' -H 'Host: app.recordant.test' http://127.0.0.1:8000/login)" == 200 ]] || wrong "it answers"
  ok "it answers"
  asked() { curl -s -o /dev/null -w '%{http_code}' -H "Host: 10.20.0.5:8000" "http://127.0.0.1:8000$1"; }
  [[ "$(asked /up) $(asked /login)" == "200 400" ]] || wrong "it answers the load balancer, and nobody else, under another name"
  ok "it answers the load balancer, and nobody else, under another name"
  sudo systemctl is-active recordant-web recordant-mail recordant-export recordant-schedule
  for unit in recordant-web recordant-mail recordant-export recordant-schedule; do
    pid="$(systemctl show --property MainPID --value "$unit")"
    [[ "$(ps -o user= -p "$pid")" == recordant ]] || wrong "$unit runs as the app's user"
    [[ "$(sudo awk '/^NoNewPrivs/ { print $2 }' "/proc/$pid/status")" == 1 ]] || wrong "$unit gets no more rights"
  done
  ok "each program is the app's own user, who gets no more rights"
  sudo systemctl is-active recordant-restore-check.timer || wrong "restored backups are looked at"
  # There is nothing of AWS here to ask, so it goes as far as asking.
  sudo systemctl start recordant-restore-check 2> /dev/null || true
  sudo journalctl -u recordant-restore-check --no-pager | grep -qE "botocore.exceptions|NoCredentials" || { sudo journalctl -u recordant-restore-check --no-pager | tail -n 20; wrong "the look at restored backups starts"; }
  ok "restored backups are looked at every hour"
  # The schedule's first minute: the server writes down how it is (W7.6).
  for _ in $(seq 100); do reported="$(python3 scripts/infrastructure-server.py reported web)"; [[ "$reported" != yes ]] || break; sleep 4; done
  [[ "$reported" == yes ]] || { sudo journalctl -u recordant-schedule --no-pager | tail -n 20; wrong "what has its time runs"; }
  ok "what has its time runs"
else
  theirs() { sudo systemctl --user --machine recordant@ "$@"; }
  # As its programs are: started by that user's systemd, with its limits.
  inside() { sudo systemd-run --quiet --user --machine recordant@ --wait --pipe --collect "$@"; }
  theirs is-active recordant-scanner recordant-scan recordant-read recordant-pictures recordant-ai recordant-signatures.timer recordant-images.timer
  ok "its programs run, and the virus scanner with them"
  inside podman info --format '{{.Host.Security.Rootless}} {{.Host.CgroupsVersion}} {{.Host.CgroupManager}}' | grep -qx "true v2 systemd" || wrong "podman without root, with limits that hold"
  ok "podman runs without root, with limits that hold"
  # The limits the file tools ask for (W3.4): without them no file is opened.
  inside podman run --rm --network none --memory 64m --memory-swap 64m --pids-limit 10 recordant-tools true || wrong "the file tools start with their limits"
  ! inside podman run --rm --network none --memory 64m --memory-swap 64m recordant-tools sh -c "head -c 200m /dev/zero | tail" > /dev/null 2>&1 || wrong "a tool that takes too much memory is stopped"
  ok "the file tools start, and one that takes too much memory is stopped"
  # As every week (Q6, D-258): made anew, and nothing of the old ones stays.
  images() { inside podman images --all --quiet --no-trunc | sort -u; }
  before="$(images)"
  theirs start recordant-images || wrong "the images are made anew"
  after="$(images)"
  [[ "$before" != "$after" ]] || wrong "the images are new ones"
  [[ "$(wc -l <<< "$before")" == "$(wc -l <<< "$after")" ]] || wrong "the old images go"
  ok "the images are made anew, and the old ones go"
  inside python3 - /var/lib/recordant/antivirus/socket/clamd.sock < scripts/clamav-check.py || wrong "the virus scanner finds a virus"
  ok "the virus scanner has new signatures and finds a virus"
  # Azure, whose machine this is, answers at the address where AWS does.
  ! inside curl -s -m 5 -o /dev/null http://169.254.169.254/ || wrong "the app's user cannot ask for the server's rights"
  curl -s -m 5 -o /dev/null http://169.254.169.254/ || wrong "another user can, so the refusal is ours"
  ok "the app's user cannot ask for the server's own rights"
  python3 scripts/infrastructure-server.py ask-worker
  for _ in $(seq 60); do reported="$(python3 scripts/infrastructure-server.py reported worker)"; [[ "$reported" != yes ]] || break; sleep 2; done
  [[ "$reported" == yes ]] || wrong "it does the jobs that wait"
  ok "it does the jobs that wait"
fi

echo "-- what it refuses"
python3 scripts/infrastructure-server.py unsafe "$server"
! update > "$work/refused.log" 2>&1 || wrong "an unsafe setting is refused"
grep -q "APP_DEBUG must be false" "$work/refused.log" || { cat "$work/refused.log"; wrong "the unsafe setting is named"; }
! sudo grep -q 'APP_DEBUG="true"' /etc/recordant/settings || wrong "the old settings stay"
python3 scripts/infrastructure-server.py safe "$server"
python3 scripts/infrastructure-server.py another
! update > "$work/refused.log" 2>&1 || wrong "a release that is not ours is refused"
grep -q "is not the one that was made" "$work/refused.log" || { cat "$work/refused.log"; wrong "the release is named"; }
[[ "$(readlink /opt/recordant/current)" == "$running" ]] || wrong "the release that ran stays"
if [[ "$server" == web ]]; then curl -sfo /dev/null http://127.0.0.1:8000/up || wrong "and still answers"; fi
ok "an unsafe setting and a changed release are refused, and what ran goes on"
echo "server: $server is as it should be"

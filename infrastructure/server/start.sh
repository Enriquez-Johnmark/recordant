#!/usr/bin/env bash
# Starts the release that is now current, or starts it again.
#
# Usage: start.sh web|worker, as root
set -euo pipefail

if [[ "$1" == web ]]; then
  systemctl daemon-reload
  systemctl restart systemd-journald
  systemctl enable --quiet recordant-web recordant-mail recordant-export recordant-schedule
  systemctl restart recordant-web recordant-mail recordant-export recordant-schedule
  systemctl enable --quiet recordant-restore-check.timer
  systemctl restart recordant-restore-check.timer
  for _ in $(seq 60); do
    if curl -sfo /dev/null http://127.0.0.1:8000/up; then exit; fi
    sleep 1
  done
  journalctl --unit recordant-web --lines 20 --no-pager >&2
  echo "start: the app does not answer" >&2
  exit 1
fi

# The worker's programs belong to its own user, whose podman they use, so they
# run in that user's systemd, which starts with the server.
systemctl daemon-reload
systemctl restart systemd-journald
loginctl enable-linger recordant
for _ in $(seq 30); do
  [[ ! -S "/run/user/$(id -u recordant)/bus" ]] || break
  sleep 1
done
theirs() { systemctl --user --machine recordant@ "$@"; }
# What a program of theirs said, when it does not start.
starts() {
  if ! theirs "$1" "${@:2}"; then
    for unit in "${@:2}"; do journalctl "_SYSTEMD_USER_UNIT=${unit%.service}.service" --lines 40 --no-pager >&2; done
    echo "start: the worker's programs do not all start" >&2
    exit 1
  fi
}
theirs daemon-reload
# The images of the file tools are made here, from this release: the first
# time that takes some minutes.
starts start recordant-images
# The scanner needs signatures before it starts.
starts start recordant-signatures
theirs enable --quiet recordant-scanner recordant-signatures.timer recordant-images.timer recordant-scan recordant-read recordant-pictures recordant-ai
starts restart recordant-scanner recordant-scan recordant-read recordant-pictures recordant-ai
theirs restart recordant-signatures.timer recordant-images.timer
theirs is-active recordant-scanner recordant-scan recordant-read recordant-pictures recordant-ai

#!/usr/bin/env bash
# The virus scanner and its updater (W3.4, D-110, D-190), each in a container
# of its own.
#
#   scripts/clamav.sh start     start the scanner, and wait until it answers
#   scripts/clamav.sh update    fetch new signatures, once
#   scripts/clamav.sh stop      stop the scanner
#
# The scanner has no network. The updater has one, and reaches neither the
# scanner nor any file: it only writes the signatures that the scanner reads.
# Run it a few times a day; the scanner loads what is new by itself.
#
# TOOLS_ENGINE is docker (the default) or podman, and ANTIVIRUS_FOLDER where
# the scanner's socket is: ANTIVIRUS_SOCKET of the worker names the file in it.
set -euo pipefail
cd "$(dirname "$0")/.."

image="docker.io/clamav/clamav@sha256:46eb6eaa5c37f92e472b9347090a5bb09f6d2ed57a0fce36af0843ddea98eddd"
engine="${TOOLS_ENGINE:-docker}"
folder="${ANTIVIRUS_FOLDER:-/tmp/recordant-clamav}"
signatures=recordant-clamav-signatures
# Its own user in the image, never root.
as=(--user 100:101 --cap-drop ALL --security-opt no-new-privileges --read-only)

case "${1:-}" in
  start)
    "$engine" rm --force recordant-clamav >/dev/null 2>&1 || true
    # Only we get into the folder, and the scanner into the one inside it.
    mkdir -p -m 700 "$folder" && [ -O "$folder" ] && chmod 700 "$folder"
    # A file waits in "scan" while it is looked at: 2 GB is too much for memory.
    mkdir -p "$folder/socket" "$folder/scan" && chmod 777 "$folder/socket" "$folder/scan"
    rm -rf "${folder:?}/socket/clamd.sock" "${folder:?}/scan/"clamav-*
    "$engine" run --detach --name recordant-clamav --restart unless-stopped \
      --network none --no-healthcheck "${as[@]}" --memory 4g --memory-swap 4g --pids-limit 64 \
      --mount "type=bind,source=$PWD/containers/clamav/clamd.conf,destination=/etc/clamav/scanner.conf,readonly" \
      --mount "type=bind,source=$folder/socket,destination=/run/scanner" \
      --mount "type=volume,source=$signatures,destination=/var/lib/clamav,readonly" \
      --mount "type=bind,source=$folder/scan,destination=/scan" --tmpfs /tmp \
      --entrypoint clamd "$image" --config-file /etc/clamav/scanner.conf >/dev/null
    for _ in $(seq 120); do
      if [ -S "$folder/socket/clamd.sock" ]; then echo "The scanner is ready at $folder/socket/clamd.sock"; exit; fi
      sleep 1
    done
    "$engine" logs --tail 20 recordant-clamav >&2
    echo "The scanner did not start." >&2
    exit 1 ;;
  update)
    "$engine" run --rm "${as[@]}" --memory 2g --memory-swap 2g --pids-limit 64 \
      --mount "type=bind,source=$PWD/containers/clamav/freshclam.conf,destination=/etc/clamav/updater.conf,readonly" \
      --mount "type=volume,source=$signatures,destination=/var/lib/clamav" --tmpfs /tmp \
      --entrypoint freshclam "$image" --config-file /etc/clamav/updater.conf --stdout ;;
  stop) "$engine" rm --force recordant-clamav >/dev/null ;;
  *) sed -n '2,8p' "$0" >&2; exit 2 ;;
esac

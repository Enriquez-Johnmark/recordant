#!/bin/bash
# What a new server does when it first starts (W7.7, D-209): it writes down
# what it is, and puts the current release on itself. OpenTofu fills in the
# names; nothing here is secret, since whoever may look at the server's
# description may read it.
set -euo pipefail

mkdir -p /etc/recordant
cat > /etc/recordant/server <<'SERVER'
SERVER=${server}
REGION=${region}
SETTINGS=${settings}
RELEASES=${releases}
SERVER

cat > /usr/local/sbin/recordant-update <<'UPDATE'
${update}
UPDATE
chmod 755 /usr/local/sbin/recordant-update

export DEBIAN_FRONTEND=noninteractive
apt-get update -q
apt-get install -qy --no-install-recommends python3-boto3
/usr/local/sbin/recordant-update

#!/usr/bin/env bash
# Sets a server up as this release needs it (W7.7, D-209). Safe to run again:
# every update does.
#
# Usage: setup.sh web|worker, as root, from the release's folder
set -euo pipefail
server="$1"
here="$(cd "$(dirname "$0")" && pwd)"

export DEBIAN_FRONTEND=noninteractive
if [[ "$server" == worker && ! -x /usr/bin/podman ]]; then
  # Podman without root: a file that breaks out of its container finds itself
  # a user of this server who may do next to nothing (D-190).
  apt-get update -q
  apt-get install -qy --no-install-recommends \
    podman uidmap slirp4netns fuse-overlayfs crun netavark aardvark-dns catatonit dbus-user-session
fi

# The app's own user, who can neither sign in nor change the app.
id recordant >/dev/null 2>&1 ||
  useradd --system --user-group --create-home --home-dir /var/lib/recordant --shell /usr/sbin/nologin recordant
install -d -o recordant -g recordant -m 700 /var/lib/recordant /var/lib/recordant/storage /var/lib/recordant/storage/logs
install -d -o root -g recordant -m 750 "/etc/recordant"
install -m 755 "$here/update.py" "/usr/local/sbin/recordant-update"

# Whose signature the database's certificate has. AWS's own authority signs
# it, which no system knows by itself.
install -m 644 "$here/database-ca.pem" "/etc/recordant/database-ca.pem"

# The app's log lines are kept 30 days (D-062), and the system's with them.
install -D -m 644 "$here/journald.conf" "/etc/systemd/journald.conf.d/recordant.conf"
# Security updates of the system install themselves; Ubuntu does that on its
# own. A new kernel needs a restart: at 02:05 in Manila, before what runs at night.
install -m 644 "$here/upgrades.conf" "/etc/apt/apt.conf.d/60recordant"

if [[ "$server" == web ]]; then
  install -m 644 "$here"/web/* "/etc/systemd/system/"
else
  install -d "/etc/systemd/user"
  install -m 644 "$here"/worker/* "/etc/systemd/user/"
  # Numbers for the users inside the containers, which nobody else has.
  grep -q '^recordant:' /etc/subuid || usermod --add-subuids 200000-265535 --add-subgids 200000-265535 recordant
  # What this user runs opens strangers' files. It needs none of the server's
  # own rights, which AWS gives at this address to whoever asks.
  slice="/etc/systemd/system/user-$(id -u recordant).slice.d"
  install -D -m 644 "$here/no-rights.conf" "$slice/recordant.conf"
fi

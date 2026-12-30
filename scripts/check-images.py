#!/usr/bin/env python3
"""Looks through the images our servers run for known weaknesses (Q6, D-258).

    check-images.py             all of them
    check-images.py NAME ...    these alone: tools, reader, meaning, clamav

It fails for a high or critical weakness that has a fix, and for any that is
known to be used in attacks, unless ACCEPTED has it with a reason and a day.
The rest is counted: most of it Debian has judged and will not change. An
entry of ACCEPTED fails too once its day has passed, or when it is no longer
needed.

First of all it looks through an image with an old package in it, which it has
to find: a scanner that finds nothing any more must not look like good news.

Grype does the looking, in containers of its own. The one with a network
fetches what is known and is given nothing else; the one that reads an image
has no network, and gets the image as a file, never Docker itself.

What is known is about 4 GB and is unpacked for two minutes. It is kept in
IMAGE_SCAN_CACHE, and fetched again when it is older than a day.
"""

import datetime
import json
import os
import re
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# Grype 0.124.0.
GRYPE = "docker.io/anchore/grype@sha256:4a04a5aa499cf7b31034a7a64adc098d642ab35b76535db878503dfacf8e9a77"
CACHE = Path(os.environ.get("IMAGE_SCAN_CACHE", Path.home() / ".cache/recordant-image-scan"))

# The images made from a folder of ours. That of ClamAV is in scripts/clamav.sh.
OURS = {"tools": "containers/tools", "reader": "containers/reader", "meaning": "containers/meaning"}

# How long a finding can be accepted before someone looks at it again.
LONGEST = datetime.timedelta(days=90)

NO_PROGRAM = (
    "the scanner starts clamd and has no network, the updater starts freshclam: neither starts a program of BusyBox"
)
# What we accept: the image, the package, the weakness ("*" for any, only where
# none of the package is ever reached), until when, and why.
ACCEPTED: list[tuple[str, str, str, str, str]] = [
    (
        "reader",
        "ffmpeg",
        "*",
        "2027-03-30",
        "it comes inside opencv-python-headless, whose newest version has it; OpenCV uses it for video alone, "
        "and read.py opens pictures; no network, a container for each file",
    ),
    ("clamav", "busybox", "CVE-2026-124747", "2027-03-30", NO_PROGRAM),
    ("clamav", "busybox", "CVE-2026-38753", "2027-03-30", NO_PROGRAM),
    ("clamav", "busybox", "CVE-2026-38755", "2027-03-30", NO_PROGRAM),
    ("clamav", "busybox-binsh", "CVE-2026-124747", "2027-03-30", NO_PROGRAM),
    ("clamav", "busybox-binsh", "CVE-2026-38753", "2027-03-30", NO_PROGRAM),
    ("clamav", "busybox-binsh", "CVE-2026-38755", "2027-03-30", NO_PROGRAM),
    ("clamav", "ssl_client", "CVE-2026-124747", "2027-03-30", NO_PROGRAM),
    ("clamav", "ssl_client", "CVE-2026-38753", "2027-03-30", NO_PROGRAM),
    ("clamav", "ssl_client", "CVE-2026-38755", "2027-03-30", NO_PROGRAM),
    ("clamav", "libcurl", "CVE-2026-111484", "2027-03-30", "only where Apple's SecTrust checks certificates"),
    ("clamav", "libcurl", "CVE-2026-111878", "2027-03-30", "only with an OpenSSL provider, which freshclam sets none of"),
    ("clamav", "libcurl", "CVE-2026-111952", "2027-03-30", "only with an OpenSSL provider, which freshclam sets none of"),
    ("clamav", "libcurl", "CVE-2026-111950", "2027-03-30", "freshclam speaks to one address, by HTTPS alone"),
    ("clamav", "libcurl", "CVE-2026-111951", "2027-03-30", "of the program curl, which nothing starts"),
    ("clamav", "libcurl", "CVE-2026-111954", "2027-03-30", "of uploads; freshclam only fetches"),
    ("clamav", "libcurl", "CVE-2026-124334", "2027-03-30", "of uploads by SCP; freshclam only fetches, by HTTPS"),
    ("clamav", "libcurl", "CVE-2026-125700", "2027-03-30", "of sending email; freshclam only fetches, by HTTPS"),
    ("clamav", "libcurl", "CVE-2026-125701", "2027-03-30", "only through a proxy by HTTP/2, which we have none of"),
]

# An old package with a critical weakness that was fixed in 2022, as Python
# installs one: enough for a scanner to find, and nothing that could run.
OLD = ("pillow", "9.0.0")

Finding = tuple[str, str, str, str]


def run(*command: str, **more) -> subprocess.CompletedProcess:
    return subprocess.run(command, check=True, text=True, **more)


def grype(*command: str, inside: list[str]) -> str:
    """What Grype says to `command`, in a container with `inside` alone."""
    ran = subprocess.run(
        ["docker", "run", "--rm", "--cap-drop", "ALL", "--security-opt", "no-new-privileges", "--read-only",
         "--user", f"{os.getuid()}:{os.getgid()}", "--tmpfs", "/tmp:mode=1777",
         "--env", "GRYPE_DB_CACHE_DIR=/cache", "--env", "GRYPE_CHECK_FOR_APP_UPDATE=false",
         *inside, GRYPE, *command],
        capture_output=True, text=True,
    )
    if ran.returncode != 0:
        sys.exit(f"Grype did not finish ({' '.join(command)}):\n{ran.stderr[-3000:]}")
    return ran.stdout


def fetch_what_is_known() -> None:
    fetched = CACHE / "fetched"
    if fetched.exists() and time.time() - fetched.stat().st_mtime < 24 * 60 * 60:
        return
    CACHE.mkdir(parents=True, exist_ok=True)
    through = ["--network", "bridge"]
    # Behind a proxy of this machine.
    if proxy := os.environ.get("HTTPS_PROXY"):
        through = ["--network", "host", "--env", f"HTTPS_PROXY={proxy}"]
        if ca := os.environ.get("SSL_CERT_FILE"):
            through += ["--env", "SSL_CERT_FILE=/ca.crt", "--volume", f"{ca}:/ca.crt:ro"]
    # It unpacks what it fetches beside what it had.
    grype("db", "update", inside=[*through, "--volume", f"{CACHE}:/cache", "--env", "TMPDIR=/cache"])
    fetched.touch()


def build(name: str, folder: str | Path) -> str:
    """Make an image under a name of its own: the ones in use stay as they are."""
    tag = f"recordant-scan-{name}"
    through = []
    for proxy in ("http_proxy", "https_proxy"):
        if os.environ.get(proxy):
            through += ["--network", "host", "--build-arg", f"{proxy}={os.environ[proxy]}"]
    run("docker", "build", "--quiet", *through, "--tag", tag, str(folder), stdout=subprocess.DEVNULL)
    return tag


def image_of(name: str) -> str:
    if name in OURS:
        return build(name, ROOT / OURS[name])
    named = re.search(r'^image="(\S+@sha256:[0-9a-f]{64})"$', (ROOT / "scripts/clamav.sh").read_text(), re.M)
    if named is None:
        sys.exit("scripts/clamav.sh names no image by its digest")
    run("docker", "pull", "--quiet", named[1], stdout=subprocess.DEVNULL)
    return named[1]


def look(image: str, work: Path) -> list[dict]:
    """Every weakness Grype knows of in `image`."""
    with tempfile.TemporaryDirectory(dir=work) as folder:
        file = Path(folder) / "image.tar"
        run("docker", "save", "--output", str(file), image)
        found = grype(
            "docker-archive:/image.tar", "--output", "json",
            inside=["--network", "none", "--env", "GRYPE_DB_AUTO_UPDATE=false",
                    "--volume", f"{CACHE}:/cache:ro", "--volume", f"{file}:/image.tar:ro",
                    # It takes the image apart there.
                    "--volume", f"{folder}:/work", "--env", "TMPDIR=/work"],
        )
    return json.loads(found)["matches"]


def refused(matches: list[dict]) -> set[Finding]:
    """What has to be fixed or accepted: the package, its version, the weakness
    and what to do."""
    found = set()
    for match in matches:
        weakness, package = match["vulnerability"], match["artifact"]
        fixed = weakness["fix"]["state"] == "fixed"
        if weakness.get("knownExploited"):
            what = "known to be used in attacks"
        elif fixed and weakness["severity"] in ("High", "Critical"):
            what = weakness["severity"].lower()
        else:
            continue
        what += f", fixed in {', '.join(weakness['fix']['versions'])}" if fixed else ", not fixed yet"
        found.add((package["name"], package["version"], weakness["id"], what))
    return found


def judged(name: str, found: set[Finding], today: datetime.date) -> list[str]:
    """What is wrong with image `name`: a line for each."""
    wrong = []
    needed = set()
    for package, version, weakness, what in sorted(found):
        entry = next(
            (one for one in ACCEPTED if one[:2] == (name, package) and one[2] in ("*", weakness)), None
        )
        if entry is None:
            wrong.append(f"{name}: {package} {version} has {weakness} ({what})")
        else:
            needed.add(entry)
    for entry in ACCEPTED:
        if entry[0] != name:
            continue
        of = f"{name}: what is accepted of {entry[1]} ({entry[2]})"
        until = datetime.date.fromisoformat(entry[3])
        if entry not in needed:
            wrong.append(f"{of} is not found any more: take it out of ACCEPTED")
        elif until < today:
            wrong.append(f"{of} was accepted until {until}: look at it again")
        elif until > today + LONGEST:
            wrong.append(f"{of} is accepted for more than {LONGEST.days} days")
    return wrong


def prove_it_finds(work: Path) -> None:
    """An image with an old package in it, which has to be refused."""
    package, version = OLD
    with tempfile.TemporaryDirectory(dir=work) as folder:
        about = Path(folder) / f"site-packages/{package}-{version}.dist-info"
        about.mkdir(parents=True)
        (about / "METADATA").write_text(f"Metadata-Version: 2.1\nName: {package}\nVersion: {version}\n")
        (Path(folder) / "Dockerfile").write_text("FROM scratch\nCOPY site-packages /site-packages\n")
        found = refused(look(build("old", folder), work))
    if not any(one[0].lower() == package and "critical" in one[3] for one in found):
        sys.exit(f"The scanner does not find what is wrong with {package} {version}, so it proves nothing.")
    print(f"It finds what is wrong with {package} {version}: {len(found)} high or critical.")


def main() -> None:
    names = sys.argv[1:] or [*OURS, "clamav"]
    if unknown := set(names) - {*OURS, "clamav"}:
        sys.exit(f"No such image: {', '.join(sorted(unknown))}")
    fetch_what_is_known()
    today = datetime.datetime.now(datetime.UTC).date()
    wrong = []
    with tempfile.TemporaryDirectory(dir=os.environ.get("RUNNER_TEMP")) as work:
        prove_it_finds(Path(work))

        def one(name: str) -> tuple[str, list[dict]]:
            return name, look(image_of(name), Path(work))

        # Two at a time: each takes 1 GB of memory.
        with ThreadPoolExecutor(2) as pool:
            for name, matches in pool.map(one, names):
                found = refused(matches)
                here = judged(name, found, today)
                wrong += here
                counted = len(matches)
                print(f"{name}: {counted} known, {len(found)} to fix or accept, {len(here)} wrong", flush=True)
    if wrong:
        print("\nFix each, or accept it with its reason in ACCEPTED:", file=sys.stderr)
        sys.exit("\n".join(f"  - {line}" for line in wrong))
    print("Nothing is known of our images that is neither fixed nor accepted.")


if __name__ == "__main__":
    main()

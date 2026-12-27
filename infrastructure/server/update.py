#!/usr/bin/env python3
"""Puts the current release on this server (W7.7, D-209). Run as root: by the
server itself when it first starts, and by `scripts/infrastructure.py deploy`.

What is current is written in the releases bucket, with the release's
SHA-256. A release whose fingerprint is another, or that finds a setting
unsafe, is never started: the one that runs stays.
"""

import hashlib
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tarfile

import boto3

HERE = pathlib.Path("/etc/recordant")
APP = pathlib.Path("/opt/recordant")
KEPT = 3


def server():
    """What this server is, which its first start wrote down."""
    lines = (HERE / "server").read_text().splitlines()
    return dict(line.split("=", 1) for line in lines if line)


def settings(ssm, path):
    """This server's own settings, as systemd reads them from a file."""
    found = {
        one["Name"].rsplit("/", 1)[-1]: one["Value"]
        for page in ssm.get_paginator("get_parameters_by_path").paginate(Path=path, WithDecryption=True)
        for one in page["Parameters"]
    }
    if not found:
        sys.exit(f"update: no settings at {path}")
    for name, value in found.items():
        if not re.fullmatch(r"[A-Z][A-Z0-9_]*", name) or re.search(r'[\r\n"\\$`]', value):
            sys.exit(f"update: the setting {name} has a character that no setting of ours needs")
    return "".join(f'{name}="{value}"\n' for name, value in sorted(found.items()))


def written(path, text):
    """The app's own user may read it, nobody else, and never half of it."""
    new = path.with_name(path.name + ".new")
    with open(os.open(new, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o640), "w") as file:
        file.write(text)
    shutil.chown(new, "root", "recordant")
    return new


def unpacked(s3, bucket, wanted):
    """The folder of the release, fetched if it is not here yet."""
    releases = APP / "releases"
    releases.mkdir(parents=True, exist_ok=True)
    # Only root changes what is here, whatever this server gives new folders.
    for one in (APP, releases):
        one.chmod(0o755)
    name = wanted["release"]
    if not re.fullmatch(r"[0-9a-f]{40}", name):
        sys.exit("update: a release is named after its commit")
    folder = releases / name
    if folder.exists():
        return folder
    archive = releases / f"{name}.tar.gz"
    s3.download_file(bucket, f"{name}.tar.gz", str(archive))
    with open(archive, "rb") as file:
        found = hashlib.file_digest(file, "sha256").hexdigest()
    if found != wanted["sha256"]:
        archive.unlink()
        sys.exit(f"update: the release {name} is not the one that was made")
    part = releases / f"{name}.part"
    shutil.rmtree(part, ignore_errors=True)
    with tarfile.open(archive) as packed:
        packed.extractall(part, filter="data")
    archive.unlink()
    run("chmod", "--recursive", "u=rwX,go=rX", part)
    # What the app writes is outside its release, which it cannot change.
    (part / "storage").symlink_to("/var/lib/recordant/storage")
    part.rename(folder)
    return folder


def run(*command, **more):
    print("+", " ".join(map(str, command)), flush=True)
    subprocess.run(command, check=True, **more)


def main():
    if os.geteuid() != 0:
        sys.exit("update: run it as root")
    this = server()
    region = this["REGION"]
    s3 = boto3.client("s3", region_name=region)
    ssm = boto3.client("ssm", region_name=region)
    try:
        wanted = json.load(s3.get_object(Bucket=this["RELEASES"], Key="current.json")["Body"])
    except s3.exceptions.NoSuchKey:
        print("update: nothing was released yet")
        return
    folder = unpacked(s3, this["RELEASES"], wanted)
    given = settings(ssm, this["SETTINGS"])
    # The release sets the server up as it needs it, checks its settings
    # and starts.
    run(folder / "infrastructure/server/setup.sh", this["SERVER"], cwd=folder)
    new = written(HERE / "settings", given)
    run(folder / "infrastructure/server/check.sh", this["SERVER"], new, cwd=folder)
    new.rename(HERE / "settings")
    link = APP / "current.new"
    link.unlink(missing_ok=True)
    link.symlink_to(folder)
    link.rename(APP / "current")
    run(folder / "infrastructure/server/start.sh", this["SERVER"], cwd=folder)
    others = sorted((one for one in folder.parent.iterdir() if one != folder), key=lambda one: one.stat().st_mtime)
    for old in others[: -(KEPT - 1)]:
        shutil.rmtree(old)
    print(f"update: {this['SERVER']} runs {wanted['release']}")


if __name__ == "__main__":
    main()

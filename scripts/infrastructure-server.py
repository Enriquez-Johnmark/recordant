#!/usr/bin/env python3
"""What scripts/infrastructure-server.sh asks of the stand-in for AWS and of
the database: the same functions the operator's script uses, on made-up
names."""

import json
import os
import pathlib
import subprocess
import sys

import infrastructure
import storage_layout

ROOT = pathlib.Path(__file__).resolve().parent.parent
RELEASE = "a" * 40
SETTINGS = {
    "environment": "staging",
    "account": "123456789012",
    "host": "app.recordant.test",
    "domain": "recordant.test",
    "told": ["ops@recordant.test"],
}


class Made(infrastructure.Made):
    """What OpenTofu would have made."""

    def __init__(self, host="db.recordant.test"):
        self.settings, self.environment = SETTINGS, "staging"
        self.ssm = infrastructure.client("ssm")
        self.found = {
            "buckets": {name: name for name in storage_layout.BUCKETS},
            "key_owners": {key: f"recordant-{key}" for key in storage_layout.KEYS},
            "trusted_proxies": "10.20.0.0/24,10.20.1.0/24",
            "database": host,
            "releases": "releases",
            "settings_key": "alias/aws/ssm",
        }


def psql(login, words):
    env = {**os.environ, "PGHOST": "127.0.0.1", "PGUSER": login, "PGPASSWORD": login, "PGDATABASE": "recordant"}
    done = subprocess.run(["psql", "-qtAX", "-v", "ON_ERROR_STOP=1", "-c", words], env=env, check=True, text=True, stdout=subprocess.PIPE)
    return done.stdout.strip()


def prepare(server, host):
    made = Made(host)
    region = {"LocationConstraint": infrastructure.REGION}
    s3 = infrastructure.client("s3")
    s3.create_bucket(Bucket="releases", CreateBucketConfiguration=region)
    for user in made["key_owners"].values():
        infrastructure.client("iam").create_user(UserName=user)
    infrastructure.keys(made, "")
    # Scan-to-email switched on and off again, as this server is without it.
    for on in (True, False):
        made.settings = {**SETTINGS, "scan_to_email": on}
        infrastructure.other_settings(made)
        if any(made.has(one, "SCAN_MAIL_DOMAIN") != on for one in ("web", "worker")):
            sys.exit("NOT SO: scan-to-email is on a server when it is switched on, and only then")
    # The database, as `database` and `migrate` do through Session Manager.
    env = {**os.environ, "PGHOST": "127.0.0.1", "PGUSER": "administrator", "PGPASSWORD": "administrator", "PGDATABASE": "postgres"}
    infrastructure.provision(made, env)
    password = infrastructure.password_of(made.read("owner", "DATABASE_URL"))
    url = infrastructure.address(made, "recordant_owner", password, authority=ROOT / "infrastructure/server/database-ca.pem")
    infrastructure.run_migrations(url, ROOT / "target/debug/recordant", "staging")
    infrastructure.run_analyze(url)
    if psql("administrator", "SELECT 1 FROM pg_stat_user_tables WHERE relname = 'documents' AND last_analyze IS NOT NULL") != "1":
        sys.exit("NOT SO: the database measures itself when it is told to")
    archive = pathlib.Path("/tmp/release.tar.gz")
    fingerprint = infrastructure.pack(ROOT / "target/debug/recordant", archive)
    s3.upload_file(str(archive), "releases", f"{RELEASE}.tar.gz")
    s3.put_object(Bucket="releases", Key="current.json", Body=json.dumps({"release": RELEASE, "sha256": fingerprint}))


def main():
    match sys.argv[1:]:
        case ["prepare", server, host]:
            prepare(server, host)
        case ["reported", server]:
            print("yes" if psql("administrator", f"SELECT 1 FROM server_reports WHERE server = '{server}'") else "no")
        case ["ask-worker"]:
            # The web server's own command asks it (W7.6).
            made = Made()
            env = {"PATH": os.environ["PATH"], "APP_BASE_PATH": str(ROOT), "QUEUE_CONNECTION": "database", "CACHE_STORE": "database"}
            # Only root and the app may look where a server keeps the authority.
            here = str(ROOT / "infrastructure/server/database-ca.pem")
            env["DATABASE_URL"] = made.read("web", "DATABASE_URL").replace(infrastructure.AUTHORITY, here)
            subprocess.run([ROOT / "target/debug/recordant", "server:watch"], cwd="/", env=env, check=True)
        case ["unsafe", server]:
            Made().write(server, "APP_DEBUG", "true")
        case ["safe", server]:
            Made().write(server, "APP_DEBUG", "false")
        case ["another"]:
            s3 = infrastructure.client("s3")
            s3.put_object(Bucket="releases", Key=f"{'b' * 40}.tar.gz", Body=b"another")
            s3.put_object(Bucket="releases", Key="current.json", Body=json.dumps({"release": "b" * 40, "sha256": "0" * 64}))
        case _:
            sys.exit(__doc__)


if __name__ == "__main__":
    main()

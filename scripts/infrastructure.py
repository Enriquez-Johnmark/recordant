#!/usr/bin/env python3
"""Our AWS set-up (W7.7, D-209), for whoever operates it.
infrastructure/README.md says what to run when, and what each needs.

Usage: scripts/infrastructure.py <what> staging|production [more]

  plan-backup, apply-backup   the locked copies, with the backup account's login
  plan, apply                 everything else, with the environment's own login;
                              OpenTofu's own options may follow the environment
  keys                        a storage key for each that has none, into the settings
  keys ... --renew            a new one for each; the old ones work until the next line
  keys ... --remove-old       once every server has the new ones (deploy)
  database                    our roles in the database, each with a new password
  settings                    the servers' other settings
  sign-in ... google|microsoft
                              our client there, for people to sign in with; it
                              asks for the id and the secret
  ai ...                      our account for AI, which the worker alone asks: its
                              key, the model and what a million tokens of it cost
  release                     what `target/release` holds, for the servers
  migrate                     the database, to the release that is current
  analyze                     has the database measure itself, after a restore
  deploy                      puts the current release on every server
  rollback ... <commit>       makes an earlier release current

What is made is recorded in a bucket of the account itself. No password and no
key is in that record, nor printed: they go from here into AWS's store of
settings, encrypted, and each server reads its own.
"""

import base64
import contextlib
import getpass
import hashlib
import hmac
import json
import os
import pathlib
import re
import secrets
import socket
import subprocess
import sys
import tarfile
import tempfile
import time
import urllib.parse

import boto3

import storage_layout

ROOT = pathlib.Path(__file__).resolve().parent.parent
HERE = ROOT / "infrastructure"
TOFU = os.environ.get("TOFU", "tofu")

# Whose settings each key is: the server, and what its settings call it.
KEY_NAMES = {
    "web-quarantine": ("web", "QUARANTINE"),
    "web-originals": ("web", "ORIGINALS_READ"),
    "web-digests": ("web", "DIGESTS"),
    "web-ledger": ("web", "LEDGER"),
    "web-security": ("web", "SECURITY"),
    "web-derived": ("web", "DERIVED"),
    "worker-derived": ("worker", "DERIVED"),
    "web-exports": ("web", "EXPORTS"),
    "worker-exports": ("worker", "EXPORTS"),
    "worker-quarantine": ("worker", "QUARANTINE"),
    "worker-originals": ("worker", "ORIGINALS"),
    "worker-mail": ("worker", "SCAN_MAIL"),
}
LOGINS = {"owner": "recordant_owner", "web": "recordant_app", "worker": "recordant_worker"}
AUTHORITY = "/etc/recordant/database-ca.pem"
RELEASED = ["public", "resources/views", "containers", "scripts/clamav.sh", "scripts/tools-image.sh", "infrastructure/server"]


def read_settings(environment, folder=HERE / "settings"):
    """What the two files of settings say, as OpenTofu reads them."""
    private = folder / f"{environment}.private.tfvars.json"
    if not private.exists():
        sys.exit(f"infrastructure: write {private} first (infrastructure/README.md)")
    known = dict(re.findall(r'^(\w+)\s*=\s*(.+?)\s*$', (folder / f"{environment}.tfvars").read_text(), re.M))
    return {**{name: json.loads(value) for name, value in known.items()}, **json.loads(private.read_text())}


def variables(settings, part):
    """All that `part` takes, storage included."""
    takes = set(re.findall(r'^variable "(\w+)"', "".join(file.read_text() for file in (HERE / part).glob("*.tf")), re.M))
    given = {**settings, "storage": storage_layout.described()}
    return {name: value for name, value in given.items() if name in takes}


def tofu(part, settings, *args, capture=False):
    region = settings["backup_region"] if part == "backup" else REGION
    account = settings["backup_account"] if part == "backup" else settings["account"]
    bucket = f"recordant-{settings['environment']}-record-{account}"
    folder = HERE / part
    env = {**os.environ, "TF_DATA_DIR": str(folder / f".terraform-{settings['environment']}")}
    record(bucket, region)
    where = [f"bucket={bucket}", f"region={region}", f"key={part}.tfstate", "use_lockfile=true", "encrypt=true"]
    subprocess.run(
        [TOFU, "init", "-input=false", "-reconfigure", *(f"-backend-config={one}" for one in where)],
        cwd=folder, env=env, check=True, stdout=subprocess.DEVNULL,
    )
    if args[0] == "output":
        return json.loads(subprocess.run([TOFU, *args], cwd=folder, env=env, check=True, stdout=subprocess.PIPE).stdout)
    with tempfile.NamedTemporaryFile("w", suffix=".tfvars.json") as file:
        json.dump(variables(settings, part), file)
        file.flush()
        return subprocess.run([TOFU, *args, f"-var-file={file.name}"], cwd=folder, env=env, check=True)


def record(bucket, region):
    """The bucket with the record of what was made, with every earlier one."""
    s3 = boto3.client("s3", region_name=region)
    held = {one["Name"] for one in s3.list_buckets()["Buckets"]}
    if bucket not in held:
        s3.create_bucket(Bucket=bucket, CreateBucketConfiguration={"LocationConstraint": region})
    s3.put_public_access_block(
        Bucket=bucket,
        PublicAccessBlockConfiguration=dict.fromkeys(
            ("BlockPublicAcls", "IgnorePublicAcls", "BlockPublicPolicy", "RestrictPublicBuckets"), True
        ),
    )
    s3.put_bucket_versioning(Bucket=bucket, VersioningConfiguration={"Status": "Enabled"})


REGION = "ap-southeast-1"


def client(service):
    return boto3.client(service, region_name=REGION)


class Made:
    """What `apply` made, and the servers' settings."""

    def __init__(self, settings):
        self.settings = settings
        self.environment = settings["environment"]
        told = client("sts").get_caller_identity()["Account"]
        if told != settings["account"]:
            sys.exit(f"infrastructure: this login is for the account {told}, not for {self.environment}'s")
        self.found = {name: one["value"] for name, one in tofu("site", settings, "output", "-json").items()}
        self.ssm = client("ssm")

    def __getitem__(self, name):
        return self.found[name]

    def path(self, server, name):
        return f"/recordant/{self.environment}/{server}/{name}"

    def has(self, server, name):
        try:
            self.ssm.get_parameter(Name=self.path(server, name))
        except self.ssm.exceptions.ParameterNotFound:
            return False
        return True

    def read(self, server, name):
        return self.ssm.get_parameter(Name=self.path(server, name), WithDecryption=True)["Parameter"]["Value"]

    def write(self, server, name, value):
        self.ssm.put_parameter(
            Name=self.path(server, name), Value=value, Type="SecureString", KeyId=self["settings_key"], Overwrite=True
        )
        print(f"set: {server} {name}")

    def forget(self, server, name):
        if self.has(server, name):
            self.ssm.delete_parameter(Name=self.path(server, name))
            print(f"not set any more: {server} {name}")


def keys(made, how):
    """A storage key for each of our keys' owners, straight into the settings
    of the server it is for."""
    iam = client("iam")
    for key, user in made["key_owners"].items():
        server, name = KEY_NAMES[key]
        held = sorted(iam.list_access_keys(UserName=user)["AccessKeyMetadata"], key=lambda one: one["CreateDate"])
        has_one = bool(held) and made.has(server, f"{name}_ACCESS_KEY_ID")
        if how == "--remove-old":
            for old in held:
                if has_one and old["AccessKeyId"] != made.read(server, f"{name}_ACCESS_KEY_ID"):
                    iam.delete_access_key(UserName=user, AccessKeyId=old["AccessKeyId"])
                    print(f"removed: an old key of {user}")
            continue
        if has_one and how != "--renew":
            continue
        if len(held) == 2:
            sys.exit(f"infrastructure: {user} still has an old key: keys --remove-old first")
        new = iam.create_access_key(UserName=user)["AccessKey"]
        made.write(server, f"{name}_ACCESS_KEY_ID", new["AccessKeyId"])
        made.write(server, f"{name}_SECRET_ACCESS_KEY", new["SecretAccessKey"])


def address(made, login, password, host=None, authority=AUTHORITY):
    """A login's address. A server asks that the database is the one named and
    that its certificate is AWS's."""
    mode = "verify-full" if host is None else "verify-ca"
    asked = urllib.parse.urlencode({"sslmode": mode, "sslrootcert": authority}, safe="/")
    return f"postgres://{login}:{password}@{host or made['database']}/recordant?{asked}"


@contextlib.contextmanager
def database(made):
    """The database, as if it were on this computer. It has no address
    outside: Session Manager takes us there through a web server, so the name
    is not what its certificate says and only who signed it is looked at."""
    with socket.socket() as free:
        free.bind(("127.0.0.1", 0))
        port = free.getsockname()[1]
    asked = {"host": [made["database"]], "portNumber": ["5432"], "localPortNumber": [str(port)]}
    through = subprocess.Popen(
        [
            "aws", "ssm", "start-session", "--region", REGION, "--target", made["servers"][0],
            "--document-name", "AWS-StartPortForwardingSessionToRemoteHost", "--parameters", json.dumps(asked),
        ],
        stdout=subprocess.DEVNULL,
    )  # fmt: skip
    try:
        for _ in range(60):
            with socket.socket() as asked_now:
                if asked_now.connect_ex(("127.0.0.1", port)) == 0:
                    break
            time.sleep(0.5)
        else:
            sys.exit("infrastructure: no way to the database (is the Session Manager plugin installed?)")
        yield f"127.0.0.1:{port}"
    finally:
        through.terminate()


def set_up_database(made):
    """The roles of database/provision.sql, each login with a new password."""
    held = json.loads(client("secretsmanager").get_secret_value(SecretId=made["database_administrator"])["SecretString"])
    with database(made) as host:
        name, port = host.split(":")
        env = {
            **os.environ,
            "PGHOST": name, "PGPORT": port, "PGUSER": held["username"], "PGPASSWORD": held["password"],
            "PGDATABASE": "postgres", "PGSSLMODE": "verify-ca", "PGSSLROOTCERT": str(HERE / "server/database-ca.pem"),
        }  # fmt: skip
        provision(made, env)


def provision(made, env):
    passwords = {server: secrets.token_urlsafe(32) for server in LOGINS}
    psql = ["psql", "--no-psqlrc", "--quiet", "--set", "ON_ERROR_STOP=1"]
    subprocess.run(
        [*psql, "--set", "owner=recordant_owner", "--set", "database=recordant", "--file", ROOT / "database/provision.sql"],
        env=env, check=True,
    )  # fmt: skip
    # The database never sees the passwords themselves, nor does its log.
    words = "".join(f"ALTER ROLE {LOGINS[server]} PASSWORD '{scram(password)}';\n" for server, password in passwords.items())
    subprocess.run(psql, env=env, check=True, input=words, text=True)
    for server, password in passwords.items():
        made.write(server, "DATABASE_URL", address(made, LOGINS[server], password))


def scram(password):
    """The password as PostgreSQL keeps it, so that it never sees the other."""
    salt, rounds = secrets.token_bytes(16), 4096
    salted = hashlib.pbkdf2_hmac("sha256", password.encode(), salt, rounds)
    ours = hashlib.sha256(hmac.digest(salted, b"Client Key", "sha256")).digest()
    theirs = hmac.digest(salted, b"Server Key", "sha256")
    words = [base64.b64encode(one).decode() for one in (salt, ours, theirs)]
    return f"SCRAM-SHA-256${rounds}:{words[0]}${words[1]}:{words[2]}"


def other_settings(made):
    """All that is no password and no key. Each server's own: the worker's
    hold nothing that opens a session or sends an email (D-189)."""
    given, buckets = made.settings, made["buckets"]
    both = {
        "APP_NAME": "Recordant",
        "APP_ENV": made.environment,
        "APP_DEBUG": "false",
        "QUEUE_CONNECTION": "database",
        "LOG_CHANNEL": "stderr",
        "LOG_LEVEL": "info",
        "STORAGE_REGION": REGION,
        "QUARANTINE_BUCKET": buckets["recordant-quarantine"],
        "ORIGINALS_BUCKET": buckets["recordant-originals"],
        "DERIVED_BUCKET": buckets["recordant-derived"],
        "EXPORTS_BUCKET": buckets["recordant-exports"],
        "SCAN_MAIL_BUCKET": buckets["recordant-mail"],
        # Not there until scans may be sent by email (W10.4, D-256).
        "SCAN_MAIL_DOMAIN": f"in.{given['domain']}" if given.get("scan_to_email") else None,
        # Only with our account for it and the lawyer's word (W14.1, CT-15).
        "AI": "true" if given.get("ai") else "false",
    }
    web = {
        "APP_URL": f"https://{given['host']}",
        "PASSKEY_DOMAIN": given["domain"],
        "TRUSTED_PROXIES": made["trusted_proxies"],
        "SERVER_HOST": "0.0.0.0",
        "SERVER_PORT": "8000",
        "SESSION_DRIVER": "database",
        "SESSION_LIFETIME": "60",
        "CACHE_STORE": "database",
        "MAIL_MAILER": "ses",
        "MAIL_FROM_ADDRESS": f"no-reply@{given['domain']}",
        "MAIL_QUEUE": "mail",
        "AWS_DEFAULT_REGION": REGION,
        "ALERTS_TO": ",".join(given["told"]),
        # Only once the contract says so (W9.1, D-095).
        "SUPPORT_ACCESS": "true" if given.get("support_access") else "false",
        # Only once a native speaker has read it (W15.9, D-253).
        "FILIPINO": "true" if given.get("filipino") else "false",
        "DIGESTS_BUCKET": buckets["recordant-digests"],
        # Free, also for a business: one request a second (W11.6, D-226).
        "TIMESTAMP_URL": "https://freetsa.org/tsr",
        "SECURITY_BUCKET": buckets["recordant-security"],
        "LEDGER_BUCKET": buckets["recordant-ledger"],
    }
    worker = {
        "CACHE_STORE": "memory",
        "TOOLS_ENGINE": "podman",
        "ANTIVIRUS_SOCKET": "/var/lib/recordant/antivirus/socket/clamd.sock",
    }
    for server, own in (("web", web), ("worker", worker)):
        for name, value in {**both, **own}.items():
            # AWS keeps no empty setting, and the app takes none as not set.
            if value is None:
                made.forget(server, name)
            else:
                made.write(server, name, value)
    # Never made again by itself: with another key everyone is signed out and
    # no authenticator app fits any more.
    if not made.has("web", "APP_KEY"):
        made.write("web", "APP_KEY", "base64:" + base64.b64encode(secrets.token_bytes(32)).decode())
    # The one key both servers have (W14.7): passwords of files that wait for
    # the worker are under it. Made again, one that waits is asked for again.
    if not (made.has("web", "UNLOCK_KEY") and made.has("worker", "UNLOCK_KEY")):
        key = secrets.token_urlsafe(32)
        for server in ("web", "worker"):
            made.write(server, "UNLOCK_KEY", key)


def sign_in(made, provider):
    """Our client at Google or Microsoft (W15.8), which only the web server
    has. What is typed is not shown."""
    name = provider.upper()
    given = [getpass.getpass(f"{name}_CLIENT_{part}: ").strip() for part in ("ID", "SECRET")]
    if not all(given):
        sys.exit("infrastructure: both are needed, and nothing was changed")
    for part, value in zip(("ID", "SECRET"), given):
        made.write("web", f"{name}_CLIENT_{part}", value)


def git(*args):
    return subprocess.run(["git", *args], cwd=ROOT, check=True, text=True, stdout=subprocess.PIPE).stdout.strip()


def pack(binary, archive):
    """The release: the app, what it reads while it runs, and how a server is
    set up for it."""
    with tarfile.open(archive, "w:gz") as packed:
        packed.add(binary, "recordant")
        for one in RELEASED:
            packed.add(ROOT / one, one, filter=lambda file: None if file.name.endswith(("__pycache__", "/hot")) else file)
    with open(archive, "rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def ask_for_ai(made):
    """Our account for AI (W14.1, D-259), which only the worker has. A new
    model has new prices, so they are asked for together. The key is not
    shown."""
    key = getpass.getpass("AI_KEY: ").strip()
    given = {name: input(f"{name}: ").strip() for name in ("AI_MODEL", "AI_PRICE_IN", "AI_PRICE_OUT")}
    if not key or not all(given.values()):
        sys.exit("infrastructure: all four are needed, and nothing was changed")
    for name, value in {"AI_KEY": key, **given}.items():
        made.write("worker", name, value)


def release(made):
    if git("status", "--porcelain"):
        sys.exit("infrastructure: a release is a commit, and here are changes without one")
    name = git("rev-parse", "HEAD")
    s3 = client("s3")
    with tempfile.TemporaryDirectory() as folder:
        archive = pathlib.Path(folder) / "release.tar.gz"
        fingerprint = pack(ROOT / "target/release/recordant", archive)
        s3.upload_file(str(archive), made["releases"], f"{name}.tar.gz")
    s3.put_object(Bucket=made["releases"], Key=f"{name}.json", Body=json.dumps({"release": name, "sha256": fingerprint}))
    make_current(made, name)


def make_current(made, name):
    client("s3").copy_object(
        Bucket=made["releases"], Key="current.json", CopySource={"Bucket": made["releases"], "Key": f"{name}.json"}
    )
    print(f"current: {name}")


@contextlib.contextmanager
def as_owner(made):
    """The database's address with the owner's login, which no server has."""
    password = password_of(made.read("owner", "DATABASE_URL"))
    with database(made) as host:
        yield address(made, LOGINS["owner"], password, host, HERE / "server/database-ca.pem")


def migrate(made):
    with as_owner(made) as url:
        run_migrations(url, ROOT / "target/release/recordant", made.environment)


def analyze(made):
    with as_owner(made) as url:
        run_analyze(url)


def run_analyze(url):
    """Without it a restored database does not know its own size, and a large
    company's pages are very slow (D-174)."""
    # The password goes in no argument, which others on this computer could see.
    given = urllib.parse.urlsplit(url)
    asked = dict(urllib.parse.parse_qsl(given.query))
    env = {
        "PATH": os.environ["PATH"], "PGHOST": given.hostname, "PGPORT": str(given.port or 5432), "PGUSER": given.username,
        "PGPASSWORD": given.password, "PGDATABASE": given.path.lstrip("/"),
        "PGSSLMODE": asked.get("sslmode", "prefer"), "PGSSLROOTCERT": asked.get("sslrootcert", ""),
    }  # fmt: skip
    subprocess.run(["psql", "--no-psqlrc", "--quiet", "--set", "ON_ERROR_STOP=1", "--command", "ANALYZE"], env=env, check=True)


def password_of(url):
    return urllib.parse.urlsplit(url).password


def run_migrations(url, app, environment):
    """Away from this folder, whose .env is for something else."""
    env = {"PATH": os.environ["PATH"], "APP_ENV": environment, "DATABASE_URL": url, "APP_BASE_PATH": str(ROOT)}
    with tempfile.TemporaryDirectory() as elsewhere:
        subprocess.run([app, "migrate", "--force"], cwd=elsewhere, env=env, check=True)


def deploy(made):
    """One server after the other, the worker first: when one does not start,
    the rest stay as they are."""
    ssm = made.ssm
    for server in reversed(made["servers"]):
        asked = {"commands": ["/usr/local/sbin/recordant-update"], "executionTimeout": ["3600"]}
        sent = ssm.send_command(InstanceIds=[server], DocumentName="AWS-RunShellScript", Parameters=asked)["Command"]["CommandId"]
        while True:
            time.sleep(5)
            told = ssm.get_command_invocation(CommandId=sent, InstanceId=server)
            if told["Status"] not in ("Pending", "InProgress", "Delayed"):
                break
        if told["Status"] != "Success":
            sys.exit(f"infrastructure: {server} did not take it\n{told['StandardOutputContent'][-3000:]}\n{told['StandardErrorContent'][-3000:]}")
        print(told["StandardOutputContent"].strip().splitlines()[-1])


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    what, environment, *more = sys.argv[1:]
    if environment not in ("staging", "production"):
        sys.exit(__doc__)
    settings = read_settings(environment)
    match what, more:
        case ("plan-backup" | "apply-backup" | "plan" | "apply"), options if all(one.startswith("-") for one in options):
            action, _, part = what.partition("-")
            tofu(part or "site", settings, action, *options)
        case "keys", ([] | ["--renew"] | ["--remove-old"]):
            keys(Made(settings), *more or [""])
        case "database", []:
            set_up_database(Made(settings))
        case "settings", []:
            other_settings(Made(settings))
        case "sign-in", [("google" | "microsoft") as provider]:
            sign_in(Made(settings), provider)
        case "ai", []:
            ask_for_ai(Made(settings))
        case "release", []:
            release(Made(settings))
        case "migrate", []:
            migrate(Made(settings))
        case "analyze", []:
            analyze(Made(settings))
        case "deploy", []:
            deploy(Made(settings))
        case "rollback", [name]:
            make_current(Made(settings), name)
        case _:
            sys.exit(__doc__)


if __name__ == "__main__":
    main()

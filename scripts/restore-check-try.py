#!/usr/bin/env python3
"""Tries infrastructure/server/restore-check.py without AWS (W7.5, D-255):
what it does with each restore, and what it tells the app and AWS.

The clients are checked by botocore's own stubber, so that an operation or an
argument that AWS does not know fails here. The app is a program that says
what it was asked.

Usage: scripts/restore-check-try.py, with boto3 installed
"""

import contextlib
import hashlib
import importlib.util
import io
import os
import pathlib
import sys
import tempfile

import boto3
from botocore.response import StreamingBody
from botocore.stub import ANY, Stubber

ROOT = pathlib.Path(__file__).resolve().parent.parent
PLAN = "arn:aws:backup:ap-southeast-1:123456789012:restore-testing-plan:monthly"
COPY = "awsbackup-restore-test-"
FILES = {"one": b"a lease", "two": b"an invoice"}

# Says what it was asked in $ASKED. `restore:check` fails for a host in $BAD.
APP = """#!/usr/bin/env python3
import hashlib, os, sys
open(os.environ["ASKED"], "a").write(" ".join(sys.argv[1:]) + "\\n")
if sys.argv[1] == "restore:sample":
    for name, says in %r.items():
        print(hashlib.sha256(says).hexdigest() + "  " + name)
sys.exit(1 if sys.argv[1] == "restore:check" and "bad" in sys.argv[2] else 0)
""" % (FILES,)

faults = []


def ask(what, true):
    print(("ok: " if true else "NOT SO: ") + what)
    if not true:
        faults.append(what)


def job(name, kind, status="COMPLETED", made=None, **more):
    arn = f"arn:aws:rds:ap-southeast-1:123456789012:db:{made}" if kind == "RDS" else f"arn:aws:s3:::{made}"
    return {
        "RestoreJobId": name,
        "ResourceType": kind,
        "Status": status,
        "CreatedBy": {"RestoreTestingPlanArn": PLAN},
        **({"CreatedResourceArn": arn} if made else {}),
        **more,
    }


def run(jobs, results=(), refused=False, host="copy.example.com", stored=None):
    """What the program asks the app for `jobs`, and how it ends."""
    spec = importlib.util.spec_from_file_location("restore_check", ROOT / "infrastructure/server/restore-check.py")
    program = importlib.util.module_from_spec(spec)
    sys.dont_write_bytecode = True
    spec.loader.exec_module(program)
    names = ("backup", "rds", "s3")
    clients = {
        one: boto3.client(one, region_name="ap-southeast-1", aws_access_key_id="x", aws_secret_access_key="x") for one in names
    }
    stubs = {one: Stubber(client) for one, client in clients.items()}
    stubs["backup"].add_response("list_restore_jobs", {"RestoreJobs": jobs}, {"ByCreatedAfter": ANY})
    looked = [
        one
        for one in jobs
        if one["Status"] == "COMPLETED" and one["CreatedBy"] and one["CreatedResourceArn"].rsplit(":", 1)[-1].startswith(COPY)
    ]
    for one in looked:
        name = one["CreatedResourceArn"].rsplit(":", 1)[-1]
        if one["ResourceType"] == "RDS" and not one.get("ValidationStatus"):
            found = {"DBInstances": [{"Endpoint": {"Address": host, "Port": 5432}}]}
            stubs["rds"].add_response("describe_db_instances", found, {"DBInstanceIdentifier": name})
        elif one["ResourceType"] == "S3" and not one.get("ValidationStatus"):
            for key, says in (stored if stored is not None else FILES).items():
                wanted = {"Bucket": name, "Key": key}
                if says is None:
                    stubs["s3"].add_client_error("get_object", "NoSuchKey", expected_params=wanted)
                else:
                    stubs["s3"].add_response("get_object", {"Body": StreamingBody(io.BytesIO(says), len(says))}, wanted)
    for name, status in results:
        wanted = {"RestoreJobId": name, "ValidationStatus": status, "ValidationStatusMessage": ANY}
        if refused:
            stubs["backup"].add_client_error("put_restore_validation_result", "InvalidRequestException", expected_params=wanted)
        else:
            stubs["backup"].add_response("put_restore_validation_result", {}, wanted)
    with tempfile.TemporaryDirectory() as folder:
        app, asked = pathlib.Path(folder) / "recordant", pathlib.Path(folder) / "asked"
        app.write_text(APP)
        app.chmod(0o755)
        asked.touch()
        os.environ["ASKED"] = str(asked)
        program.APP = str(app)
        program.boto3 = type("Stubbed", (), {"client": staticmethod(clients.__getitem__)})
        for stub in stubs.values():
            stub.activate()
        said = io.StringIO()
        with contextlib.redirect_stdout(said), contextlib.redirect_stderr(said):
            try:
                program.main()
                ended = 0
            except SystemExit as end:
                ended = end.code
        for stub in stubs.values():
            stub.assert_no_pending_responses()
        return asked.read_text().splitlines(), ended


def main():
    database, files = job("db", "RDS", made=f"{COPY}1"), job("s3", "S3", made=f"{COPY}2")
    ask(
        "both copies are looked at, and AWS is told that they are whole",
        run([database, files], [("db", "SUCCESSFUL"), ("s3", "SUCCESSFUL")])
        == (["restore:check copy.example.com:5432 --job=db", "restore:sample", "restore:note files whole --job=s3"], 0),
    )
    ask(
        "a database that is not whole is told to AWS, and the files are looked at all the same",
        run([database, files], [("db", "FAILED"), ("s3", "SUCCESSFUL")], host="bad.example.com")
        == (["restore:check bad.example.com:5432 --job=db", "restore:sample", "restore:note files whole --job=s3"], 1),
    )
    failed = (["restore:sample", "restore:note files failed --job=s3"], 1)
    ask("a file that changed is found", run([files], [("s3", "FAILED")], stored={**FILES, "two": b"another"}) == failed)
    ask("and one that is missing", run([files], [("s3", "FAILED")], stored={**FILES, "one": None}) == failed)
    ask(
        "a restore AWS could not make is told to the app",
        run([job("db", "RDS", "FAILED"), job("s3", "S3", "ABORTED")])
        == (["restore:note database failed --job=db", "restore:note files failed --job=s3"], 1),
    )
    ask("one that still runs waits", run([job("db", "RDS", "RUNNING"), job("s3", "S3", "PENDING")]) == ([], 0))
    done = [job("db", "RDS", made=f"{COPY}1", ValidationStatus=status) for status in ("SUCCESSFUL", "FAILED", "TIMED_OUT")]
    ask("one that was looked at is left alone", run(done) == ([], 0))
    ours = [{**database, "CreatedBy": {}}, job("ec2", "EC2", made=f"{COPY}3")]
    ask("and so is one a person made, or of something else", run(ours) == ([], 0))
    ask(
        "when another web server was first, nothing is wrong",
        run([database], [("db", "SUCCESSFUL")], refused=True) == (["restore:check copy.example.com:5432 --job=db"], 0),
    )
    asked, ended = run([job("db", "RDS", made="recordant-production")])
    ask("the real database is never taken for a copy", asked == [] and isinstance(ended, str) and "not a copy" in ended)
    if faults:
        sys.exit(f"restore-check: {len(faults)} not as they should be")


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Looks at what AWS restored from our backups (W7.5, D-255).

Once a month AWS restores the newest copy of the database and of the Original
files beside the real ones (infrastructure/site/backup.tf), and deletes both
again some hours later. Every hour the web server asks whether there is one:
the app looks at the database itself, and this program compares a sample of
the files with the fingerprints the app has of them. What was found is written
down in the app, which tells us when a backup is of no use, and in AWS.

It runs as the app's own user with the app's settings.
"""

import datetime
import hashlib
import subprocess
import sys

import boto3
from botocore.exceptions import ClientError

APP = "/opt/recordant/current/recordant"
# AWS calls what it restores for a test so.
OURS = "awsbackup-restore-test-"
WHAT = {"RDS": "database", "S3": "files"}
# A restore of longer ago is over: AWS has deleted it.
DAYS = 3


def app(*words):
    """Run a command of the app, and give whether it succeeded and what it said."""
    done = subprocess.run([APP, *words], text=True, stdout=subprocess.PIPE)
    print(done.stdout, end="", flush=True)
    return done.returncode == 0, done.stdout


def jobs(backup):
    since = datetime.datetime.now(datetime.timezone.utc) - datetime.timedelta(days=DAYS)
    for page in backup.get_paginator("list_restore_jobs").paginate(ByCreatedAfter=since):
        for job in page["RestoreJobs"]:
            if job.get("CreatedBy", {}).get("RestoreTestingPlanArn") and job.get("ResourceType") in WHAT:
                yield job


def look_at_database(name, job):
    """The app writes down itself what it finds."""
    found = boto3.client("rds").describe_db_instances(DBInstanceIdentifier=name)["DBInstances"][0]["Endpoint"]
    return app("restore:check", f"{found['Address']}:{found['Port']}", f"--job={job}")[0]


def look_at_files(bucket, job):
    said, lines = app("restore:sample")
    wrong, files = 0, [line.split("  ", 1) for line in lines.splitlines()]
    s3 = boto3.client("s3")
    for sha256, key in files:
        found = hashlib.sha256()
        try:
            for part in s3.get_object(Bucket=bucket, Key=key)["Body"].iter_chunks(1 << 20):
                found.update(part)
        except ClientError as error:
            print(f"{key}: {error}", file=sys.stderr)
        if found.hexdigest() != sha256:
            print(f"{key} is not in the copy as it was stored", file=sys.stderr)
            wrong += 1
    print(f"{len(files) - wrong} of {len(files)} files are in the copy as they were stored")
    whole = said and not wrong
    noted, _ = app("restore:note", "files", "whole" if whole else "failed", f"--job={job}")
    return whole and noted


def look(backup, job):
    """Look at one restore, and give whether it was in order."""
    what, name = WHAT[job["ResourceType"]], job["RestoreJobId"]
    if job["Status"] in ("ABORTED", "FAILED"):
        print(f"AWS could not restore the {what}: {job.get('StatusMessage', 'it does not say why')}", file=sys.stderr)
        app("restore:note", what, "failed", f"--job={name}")
        return False
    if job["Status"] != "COMPLETED" or job.get("ValidationStatus") not in (None, "VALIDATING"):
        return True
    made = job["CreatedResourceArn"].rsplit(":", 1)[-1]
    # Never the real one: a check of that would say nothing of a backup.
    if not made.startswith(OURS):
        sys.exit(f"restore-check: {made} is not a copy AWS made for a test")
    whole = (look_at_database if what == "database" else look_at_files)(made, name)
    try:
        backup.put_restore_validation_result(
            RestoreJobId=name,
            ValidationStatus="SUCCESSFUL" if whole else "FAILED",
            ValidationStatusMessage="Whole." if whole else "Not whole: the web server's log says why.",
        )
    except ClientError as error:
        # Another web server was first. The app counts a restore once.
        print(f"AWS did not take what was found: {error}", file=sys.stderr)
    return whole


def main():
    backup = boto3.client("backup")
    # Each is looked at, whatever the one before it was like.
    fine = [look(backup, job) for job in jobs(backup)]
    sys.exit(0 if all(fine) else 1)


if __name__ == "__main__":
    main()

"""Our storage: the buckets, what each keeps, and what each key may do
(W3.1, D-075, D-098c, D-100, D-188).

One description for every place: `storage-server.py` applies it to the
stand-in for S3 on a development machine and on GitHub, and
`infrastructure/` to AWS (W7.7). The app never creates or
changes a bucket: none of its keys may.
"""

import json

DAYS_TO_UNDO = 35

# What is cleaned up here is a backstop: the app does its own cleaning first.
BUCKETS = {
    # Files as they arrive, unchecked. The browser sends parts straight here.
    # Refused files stay 30 days (D-047), counted from when they were refused.
    "recordant-quarantine": {"expire": 40, "browser": True},
    # The Original files. What is deleted or overwritten stays 35 days, and
    # what is on legal hold until that is lifted (W11.2, D-235).
    "recordant-originals": {"versions": True, "old_versions": DAYS_TO_UNDO, "holds": True},
    # What is made of an Original file and can be made again: searchable
    # copies (W9.5), and the pictures to come (W3.6).
    "recordant-derived": {},
    # Mail to companies' addresses for scans, unchecked, put there by the mail
    # service (W10.4, D-256). The app removes what is over, and what an admin
    # does not decide of after 30 days.
    "recordant-mail": {"expire": 40, "mail": True},
    # The exports that companies make themselves (W9.6, D-212).
    "recordant-exports": {"expire": 7},
    # Fingerprints of the Activity log (W5.2), kept 10 years (D-062).
    "recordant-digests": {"versions": True, "lock": {"Years": 10}},
    # The copy of our Security log (W5.5, D-102), kept as long as the log.
    "recordant-security": {"versions": True, "expire": 731, "old_versions": DAYS_TO_UNDO},
    # What was permanently deleted (W7.4), locked 120 days (D-100).
    "recordant-ledger": {"versions": True, "lock": {"Days": 120}},
}

# One key per bucket and role: who holds it, and all it may do. A bucket
# without a key here has nothing that uses it yet; its work item adds it.
KEYS = {
    # Starts uploads and signs the addresses of their parts. It may see that
    # a file arrived and its size, never read one.
    "web-quarantine": {
        "recordant-quarantine": ["ListBucket"],
        "recordant-quarantine/*": ["PutObject", "AbortMultipartUpload", "ListMultipartUploadParts"],
    },
    # It lists only when a company has left, to remove what is still there
    # (W7.3, D-200).
    "worker-quarantine": {
        "recordant-quarantine": ["ListBucket"],
        "recordant-quarantine/*": ["GetObject", "DeleteObject", "AbortMultipartUpload"],
    },
    # Gives a file to someone who may download it (W3.6, D-192), and can
    # neither list what is there nor change any of it.
    "web-originals": {
        "recordant-originals/*": ["GetObject"],
    },
    # Adds the fingerprints of the Activity log and lists them (W5.2,
    # D-197). It can take none away, and the bucket lets nobody do so.
    "web-digests": {
        "recordant-digests": ["ListBucketVersions", "GetBucketObjectLockConfiguration"],
        "recordant-digests/*": ["PutObject"],
    },
    # Adds what was permanently deleted and lists it, as after a restore, and
    # can take nothing away (W7.4, D-199).
    "web-ledger": {
        "recordant-ledger": ["ListBucketVersions"],
        "recordant-ledger/*": ["PutObject"],
    },
    # Adds to the copy of the Security log, and can neither read nor remove
    # any of it (W5.5, D-198).
    "web-security": {"recordant-security/*": ["PutObject"]},
    # Gives a searchable copy to someone who may download it (W9.5, D-213).
    "web-derived": {"recordant-derived/*": ["GetObject"]},
    # Adds and removes them, and lists them to find what no row names. It reads
    # an unlocked copy, which stands in for its file in all that is made of it
    # (W14.7, D-219).
    "worker-derived": {
        "recordant-derived": ["ListBucket"],
        "recordant-derived/*": ["GetObject", "PutObject", "DeleteObject"],
    },
    # Adds the export of a company and gives it to the admin who asked. It
    # can neither list what is there nor remove any of it (W9.6, D-212).
    "web-exports": {"recordant-exports/*": ["PutObject", "GetObject", "AbortMultipartUpload"]},
    # Removes one that was withdrawn, and all of a company that has left, and
    # can read none.
    "worker-exports": {
        "recordant-exports": ["ListBucket"],
        "recordant-exports/*": ["DeleteObject"],
    },
    # Takes the files out of the mail that arrived, and removes it. The web
    # server has no key to what people write (W10.4, D-256).
    "worker-mail": {
        "recordant-mail": ["ListBucket"],
        "recordant-mail/*": ["GetObject", "DeleteObject"],
    },
    "worker-originals": {
        # Also reads how long the bucket keeps what is removed.
        "recordant-originals": [
            "ListBucket",
            "ListBucketVersions",
            "GetBucketVersioning",
            "GetLifecycleConfiguration",
        ],
        # It alone locks what is on legal hold, and lifts that again.
        "recordant-originals/*": ["PutObject", "GetObject", "DeleteObject", "DeleteObjectVersion", "PutObjectLegalHold"],
    },
}


def policy(may):
    """What a key may do, in AWS's words."""
    return {
        "Version": "2012-10-17",
        "Statement": [
            {
                "Effect": "Allow",
                "Action": [f"s3:{action}" for action in actions],
                "Resource": f"arn:aws:s3:::{resource}",
            }
            for resource, actions in may.items()
        ],
    }


def lifecycle(rules):
    """What storage removes by itself."""
    found = [{"ID": "unfinished-uploads", "AbortIncompleteMultipartUpload": {"DaysAfterInitiation": 7}}]
    if days := rules.get("expire"):
        found.append({"ID": "expire", "Expiration": {"Days": days}})
    if days := rules.get("old_versions"):
        found.append({"ID": "old-versions", "NoncurrentVersionExpiration": {"NoncurrentDays": days}})
        found.append({"ID": "marks-of-nothing", "Expiration": {"ExpiredObjectDeleteMarker": True}})
    return [{"Status": "Enabled", "Filter": {"Prefix": ""}, **rule} for rule in found]


def described():
    """The same for infrastructure/ (W7.7), which applies it to AWS."""
    return {"buckets": BUCKETS, "keys": KEYS}


def apply(s3, iam, region, origins):
    """Make the buckets and the keys' owners. `origins` are the app's own
    addresses, from which a browser may send parts."""
    for name, rules in BUCKETS.items():
        where = {} if region == "us-east-1" else {"CreateBucketConfiguration": {"LocationConstraint": region}}
        s3.create_bucket(Bucket=name, ObjectLockEnabledForBucket=bool(rules.get("lock") or rules.get("holds")), **where)
        s3.put_public_access_block(
            Bucket=name,
            PublicAccessBlockConfiguration={
                "BlockPublicAcls": True,
                "IgnorePublicAcls": True,
                "BlockPublicPolicy": True,
                "RestrictPublicBuckets": True,
            },
        )
        if rules.get("versions"):
            s3.put_bucket_versioning(Bucket=name, VersioningConfiguration={"Status": "Enabled"})
        if lock := rules.get("lock"):
            s3.put_object_lock_configuration(
                Bucket=name,
                ObjectLockConfiguration={
                    "ObjectLockEnabled": "Enabled",
                    "Rule": {"DefaultRetention": {"Mode": "COMPLIANCE", **lock}},
                },
            )
        s3.put_bucket_lifecycle_configuration(Bucket=name, LifecycleConfiguration={"Rules": lifecycle(rules)})
        if rules.get("browser"):
            s3.put_bucket_cors(
                Bucket=name,
                CORSConfiguration={
                    "CORSRules": [
                        {
                            "AllowedOrigins": origins,
                            "AllowedMethods": ["PUT"],
                            "AllowedHeaders": ["*"],
                            "ExposeHeaders": ["ETag"],
                            "MaxAgeSeconds": 3600,
                        }
                    ]
                },
            )
    for key, may in KEYS.items():
        iam.create_user(UserName=key)
        iam.put_user_policy(UserName=key, PolicyName="storage", PolicyDocument=json.dumps(policy(may)))

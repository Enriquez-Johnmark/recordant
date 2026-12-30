#!/usr/bin/env python3
"""The stand-in for S3 on a development machine and on GitHub (W3.1, D-187).

Runs moto on 127.0.0.1:9000 with our buckets and keys, and holds each key to
what it may do, as AWS would: a key used where it has no right is refused.
When the port answers, everything is ready. Nothing is kept on disk.

Usage: scripts/storage-server.py [port]   (pip install "moto[server]")
"""

import functools
import inspect
import json
import os
import sys
import threading

os.environ.setdefault("MOTO_PORT", sys.argv[1] if len(sys.argv) > 1 else "9000")

from urllib.parse import parse_qs

import boto3
from botocore.auth import S3SigV4QueryAuth
from botocore.awsrequest import AWSRequest
from moto import settings
from moto.core import DEFAULT_ACCOUNT_ID
from moto.core.authorization import ActionAuthenticatorMixin
from moto.core.model_instances import model_data
from moto.iam.access_control import S3IAMRequest
from moto.iam.models import iam_backends
from moto.s3.exceptions import S3AccessDeniedError
from moto.s3.models import S3Backend
from moto.s3.responses import ACTION_MAP
from moto.server import ThreadedMotoServer, main

import storage_layout

REGION = "us-east-1"
port = os.environ["MOTO_PORT"]


class SignedAddress(S3IAMRequest):
    """A request whose address is signed, as a browser sends a part (moto
    itself checks only requests signed in their headers)."""

    def __init__(self, path, headers, **rest):
        asked = {name: values[0] for name, values in parse_qs(path.partition("?")[2]).items()}
        self.date = asked["X-Amz-Date"]
        self.signed = asked["X-Amz-SignedHeaders"].split(";")
        signature = asked["X-Amz-Signature"]
        said = f"Credential={asked['X-Amz-Credential']}, Signature={signature}"
        path = path.replace(f"&X-Amz-Signature={signature}", "")
        super().__init__(path=path, headers={**dict(headers), "Authorization": said}, **rest)

    def _calculate_signature(self):
        headers = {name: value for name, value in self._headers.items() if name.lower() in self.signed}
        request = AWSRequest(method=self._method, url=self._path, headers=headers)
        request.context["timestamp"] = self.date
        auth = S3SigV4QueryAuth(self._access_key.create_credentials(), self._service, self._region)
        return auth.signature(auth.string_to_sign(request, auth.canonical_request(request)), request)


check = ActionAuthenticatorMixin._authenticate_and_authorize_action


def check_signed_addresses_too(self, iam_request_cls, resource="*"):
    # Before it sends a part, a browser asks whether this site may. S3 answers
    # that from the bucket's CORS rules, to anyone.
    if self.method == "OPTIONS":
        return
    if settings.INITIAL_NO_AUTH_ACTION_COUNT == 0 and "Authorization" not in self.headers:
        if "X-Amz-Signature=" not in self.uri:
            raise S3AccessDeniedError()
        iam_request_cls = SignedAddress
    check(self, iam_request_cls, resource)


ActionAuthenticatorMixin._authenticate_and_authorize_action = check_signed_addresses_too
# moto takes a question about a bucket's lock for one about what is in it.
ACTION_MAP["BUCKET"]["GET"]["object-lock"] = "GetBucketObjectLockConfiguration"

# moto answers many requests at once and keeps everything in plain dicts, so
# of two changes at the same moment one could be lost, and a list could fail
# halfway. Here each waits for the one before it.
one_at_a_time = threading.RLock()


def in_turn(method):
    @functools.wraps(method)
    def waits(*args, **named):
        with one_at_a_time:
            return method(*args, **named)

    return waits


for name, method in list(vars(S3Backend).items()):
    if inspect.isfunction(method) and not name.startswith("__"):
        setattr(S3Backend, name, in_turn(method))


class Forgets(list):
    """moto keeps a list of all it ever made, for a screen we do not use, and
    so everything stays in memory: 6.5 GB after some hours of tests. Without
    the list it was 0.7 GB after a full check."""

    def append(self, made):
        pass


for models in model_data.values():
    for model in models.values():
        model.instances_tracked = Forgets()

# Set up on a port of its own; both serve the same storage.
setup = ThreadedMotoServer(ip_address="127.0.0.1", port=0, verbose=False)
setup.start()
address = "http://{}:{}".format(*setup.get_host_and_port())
ours = {"endpoint_url": address, "region_name": REGION, "aws_access_key_id": "setup", "aws_secret_access_key": "setup"}
iam = boto3.client("iam", **ours)
storage_layout.apply(
    boto3.client("s3", **ours), iam, REGION, ["http://127.0.0.1:8000", "http://localhost:8000"]
)
# AWS makes up each key. Here they are the ones in .env.example and
# .env.worker.example, so that a restart changes nothing for the app.
for user in storage_layout.KEYS:
    iam.create_access_key(UserName=user)
# In most tests one process is both the web app and the worker.
both = {**storage_layout.KEYS["web-quarantine"]}
both["recordant-quarantine/*"] = both["recordant-quarantine/*"] + ["GetObject", "DeleteObject"]
iam.create_user(UserName="tests-quarantine")
iam.put_user_policy(
    UserName="tests-quarantine", PolicyName="storage", PolicyDocument=json.dumps(storage_layout.policy(both))
)
iam.create_access_key(UserName="tests-quarantine")
both = {"recordant-exports": ["ListBucket", "ListBucketMultipartUploads"], "recordant-exports/*": ["PutObject", "GetObject", "AbortMultipartUpload", "DeleteObject"]}
iam.create_user(UserName="tests-exports")
iam.put_user_policy(
    UserName="tests-exports", PolicyName="storage", PolicyDocument=json.dumps(storage_layout.policy(both))
)
iam.create_access_key(UserName="tests-exports")
both = {"recordant-derived": ["ListBucket"], "recordant-derived/*": ["PutObject", "GetObject", "DeleteObject"]}
iam.create_user(UserName="tests-derived")
iam.put_user_policy(
    UserName="tests-derived", PolicyName="storage", PolicyDocument=json.dumps(storage_layout.policy(both))
)
iam.create_access_key(UserName="tests-derived")
# As the mail service would, a test puts a message there (W10.4).
both = {"recordant-mail": ["ListBucket"], "recordant-mail/*": ["PutObject", "GetObject", "DeleteObject"]}
iam.create_user(UserName="tests-mail")
iam.put_user_policy(
    UserName="tests-mail", PolicyName="storage", PolicyDocument=json.dumps(storage_layout.policy(both))
)
iam.create_access_key(UserName="tests-mail")
# Someone who may do more with the digests than we ever may (W5.2), so that
# what stops them is the lock itself.
everything = ["ListBucket", "ListBucketVersions", "GetBucketObjectLockConfiguration", "PutObject", "GetObject", "DeleteObject"]
everything += ["DeleteObjectVersion", "BypassGovernanceRetention"]
iam.create_user(UserName="tests-digests")
iam.put_user_policy(
    UserName="tests-digests",
    PolicyName="storage",
    PolicyDocument=json.dumps(
        storage_layout.policy({f"{name}{of}": everything for name in ("recordant-digests", "recordant-ledger", "recordant-security") for of in ("", "/*")})
    ),
)
iam.create_access_key(UserName="tests-digests")
for user in iam_backends[DEFAULT_ACCOUNT_ID]["aws"].users.values():
    (key,) = user.access_keys
    key.access_key_id = key.secret_access_key = f"dev-{user.name}"
# From here on every request is checked.

settings.INITIAL_NO_AUTH_ACTION_COUNT = 0
setup.stop()

print(f"Storage is ready on 127.0.0.1:{port}: {', '.join(storage_layout.BUCKETS)}", flush=True)
main(["-H", "127.0.0.1", "-p", port])

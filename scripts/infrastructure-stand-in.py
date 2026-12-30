#!/usr/bin/env python3
"""Our AWS set-up, tried on a stand-in for AWS (W7.7, D-209): nothing is
bought and no account is needed.

Applies infrastructure/backup and infrastructure/site to moto and asks it what
is there: who can reach what, what each key and server may do, what is locked
and for how long, and each requirement of D-125. It cannot show that AWS
itself accepts all of it: that is staging's to show.

Usage: scripts/infrastructure-stand-in.py staging|production
       (pip install "moto[server]", and OpenTofu as `tofu` or in $TOFU)
"""

import json
import os
import pathlib
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import time

import boto3

import infrastructure
import storage_layout

ROOT = pathlib.Path(__file__).resolve().parent.parent
TOFU = os.environ.get("TOFU", "tofu")
SITE, BACKUP = "123456789012", "210987654321"
REGION = "ap-southeast-1"
ANYONE = "0.0.0.0/0"
IMAGE = "/recordant/image"

# What the owner fills in, made up.
PRIVATE = {
    "account": SITE,
    "backup_account": BACKUP,
    "host": "app.recordant.example",
    "domain": "recordant.example",
    "told": ["ops@recordant.example"],
    "image": IMAGE,
    "scan_to_email": True,
}

# What the stand-in does not know, with what hangs on it. It is read from the
# plan instead.
UNKNOWN = {
    "backup": ["aws_backup_vault_policy.copies"],
    "site": [
        "aws_backup_restore_testing_plan.monthly",
        "aws_backup_selection.here",
        "aws_budgets_budget.month",
        "aws_sesv2_email_identity.ours",
        "aws_sesv2_email_identity.scans",
    ],
}

# The stand-in itself. AWS says with a bucket's lifecycle from what size on a
# file is moved, moto does not, and OpenTofu waits until it is said.
STAND_IN = """
from moto.s3.responses import S3Response
from moto.server import main

asked = S3Response.get_bucket_lifecycle


def with_the_size(self):
    status, headers, body = asked(self)
    return status, {**headers, "x-amz-transition-default-minimum-object-size": "all_storage_classes_128K"}, body


S3Response.get_bucket_lifecycle = with_the_size
main()
"""

faults = []


def ask(what, true):
    print(("ok: " if true else "NOT SO: ") + what)
    if not true:
        faults.append(what)


def start(log):
    """A new stand-in, with nothing in it, and its address."""
    with socket.socket() as free:
        free.bind(("127.0.0.1", 0))
        port = free.getsockname()[1]
    known = {**os.environ, "MOTO_IAM_LOAD_MANAGED_POLICIES": "true"}
    server = subprocess.Popen([sys.executable, "-c", STAND_IN, "-p", str(port)], stdout=log, stderr=log, env=known)
    for _ in range(300):
        with socket.socket() as asked:
            if asked.connect_ex(("127.0.0.1", port)) == 0:
                return server, f"http://127.0.0.1:{port}"
        time.sleep(0.1)
    sys.exit("the stand-in did not start")


def tofu(folder, *args, **env):
    done = subprocess.run([TOFU, *args], cwd=folder, env={**os.environ, **env}, text=True, stdout=subprocess.PIPE)
    if done.returncode != 0:
        sys.exit(f"tofu {args[0]} in {folder.name} failed\n{done.stdout[-6000:]}")
    return done.stdout


def settings_of(environment):
    """The settings of this repository, with the owner's made up."""
    with tempfile.TemporaryDirectory() as folder:
        ours = pathlib.Path(folder)
        shutil.copy(ROOT / f"infrastructure/settings/{environment}.tfvars", ours)
        (ours / f"{environment}.private.tfvars.json").write_text(json.dumps(PRIVATE))
        return infrastructure.read_settings(environment, ours)


def apply(work, part, environment, keys, endpoint):
    """Make `part`, and give what was planned and what is recorded of it."""
    folder = work / "infrastructure" / part
    shutil.copytree(ROOT / "infrastructure" / part, folder, ignore=shutil.ignore_patterns(".terraform*"))
    (folder / "given.auto.tfvars.json").write_text(json.dumps(infrastructure.variables(settings_of(environment), part)))
    # The record stays here, and the stand-in is asked in place of AWS.
    alias = 'provider "aws" {\n  alias             = "health"\n  s3_use_path_style = true\n}\n'
    (folder / "stand_in_override.tf").write_text(
        'terraform {\n  backend "local" {}\n}\nprovider "aws" {\n  s3_use_path_style = true\n}\n'
        + (alias if part == "site" else "")
    )
    env = {
        "AWS_ENDPOINT_URL": endpoint,
        "AWS_ACCESS_KEY_ID": keys[0],
        "AWS_SECRET_ACCESS_KEY": keys[1],
        "AWS_SESSION_TOKEN": keys[2],
        # AWS puts the account's number before the name of some of its
        # addresses, which only the stand-in itself can find.
        "HTTP_PROXY": endpoint,
        "http_proxy": endpoint,
    }
    quiet = ("-input=false", "-no-color")
    tofu(folder, "init", *quiet)
    tofu(folder, "plan", *quiet, "-out=plan", **env)
    planned = json.loads(tofu(folder, "show", "-json", "plan"))["planned_values"]["root_module"]["resources"]
    tofu(folder, "apply", *quiet, "-auto-approve", *(f"-exclude={one}" for one in UNKNOWN[part]), **env)
    return {one["address"]: one["values"] for one in planned}, (folder / "terraform.tfstate").read_text()


def rules_of(ec2):
    """Who may reach whom: (group, in or out, port, from or to)."""
    names = {one["GroupId"]: one["GroupName"].rsplit("-", 1)[-1] for one in ec2.describe_security_groups()["SecurityGroups"]}
    found = set()
    for one in ec2.describe_security_group_rules()["SecurityGroupRules"]:
        other = one.get("CidrIpv4") or one.get("CidrIpv6") or names.get(one.get("ReferencedGroupInfo", {}).get("GroupId"))
        ports = one["FromPort"] if one.get("FromPort") == one.get("ToPort") else (one.get("FromPort"), one.get("ToPort"))
        found.add((names[one["GroupId"]], "out" if one["IsEgress"] else "in", ports, other))
    return found


def ask_who_reaches_whom(ec2):
    servers = {(name, "out", port, ANYONE) for name in ("web", "worker") for port in (80, 443)}
    servers |= {(name, "out", 5432, "database") for name in ("web", "worker")}
    wanted = servers | {
        ("balancer", "in", 80, ANYONE),
        ("balancer", "in", 443, ANYONE),
        ("balancer", "out", 8000, "web"),
        ("web", "in", 8000, "balancer"),
        ("database", "in", 5432, "web"),
        ("database", "in", 5432, "worker"),
    }
    # The rules AWS gives a network that is not ours come from the stand-in.
    ours = ec2.describe_vpcs(Filters=[{"Name": "tag:Project", "Values": ["recordant"]}])["Vpcs"][0]["VpcId"]
    groups = {one["GroupId"] for one in ec2.describe_security_groups(Filters=[{"Name": "vpc-id", "Values": [ours]}])["SecurityGroups"]}
    found = rules_of(Only(ec2, groups))
    ask("only the load balancer is open to people, and nothing reaches the worker", found == wanted)
    if found != wanted:
        print(f"   too much: {sorted(found - wanted, key=str)}\n   missing: {sorted(wanted - found, key=str)}")


class Only:
    """Security groups of one network."""

    def __init__(self, ec2, groups):
        self.ec2, self.groups = ec2, groups

    def describe_security_groups(self):
        found = self.ec2.describe_security_groups()["SecurityGroups"]
        return {"SecurityGroups": [one for one in found if one["GroupId"] in self.groups]}

    def describe_security_group_rules(self):
        found = self.ec2.describe_security_group_rules()["SecurityGroupRules"]
        return {"SecurityGroupRules": [one for one in found if one["GroupId"] in self.groups]}


def ask_servers(ec2, iam, environment):
    found = [
        server
        for one in ec2.describe_instances(Filters=[{"Name": "tag:Project", "Values": ["recordant"]}])["Reservations"]
        for server in one["Instances"]
    ]
    ask("there are web servers and one worker", sorted({tags(one)["Server"] for one in found}) == ["web", "worker"])
    ask("no server has a key for SSH", not any(one.get("KeyName") for one in found))
    ask(
        "a server's rights go to no tricked program and to no container",
        all(one["MetadataOptions"]["HttpTokens"] == "required" and one["MetadataOptions"]["HttpPutResponseHopLimit"] == 1 for one in found),
    )
    disks = [ec2.describe_volumes(VolumeIds=[disk["Ebs"]["VolumeId"]])["Volumes"][0] for one in found for disk in one["BlockDeviceMappings"]]
    ask("their disks are encrypted", bool(disks) and all(disk["Encrypted"] for disk in disks))
    for server, other in (("web", "worker"), ("worker", "web")):
        role = f"recordant-{environment}-{server}"
        attached = iam.list_attached_role_policies(RoleName=role)["AttachedPolicies"]
        names = iam.list_role_policies(RoleName=role)["PolicyNames"]
        may = [
            one
            for name in names
            for one in iam.get_role_policy(RoleName=role, PolicyName=name)["PolicyDocument"]["Statement"]
        ]
        read = [one for one in may if any("Parameter" in action for action in listed(one["Action"]))]
        own = [f"arn:aws:ssm:{REGION}:{SITE}:parameter/recordant/{environment}/{server}"]
        ask(
            f"the {server} server reads its own settings, and none of the {other}'s",
            not attached and len(read) == 1 and listed(read[0]["Resource"]) == own and f"/{other}" not in json.dumps(may),
        )
        looks = {what for one in may if one.get("Sid") == "WhatIsInThem" for what in listed(one["Resource"])}
        copies = {f"arn:aws:rds:{REGION}:{SITE}:db:awsbackup-restore-test-*", "arn:aws:s3:::awsbackup-restore-test-*/*"}
        ask(f"the {server} server looks {'at restored copies, and at no real database or bucket' if server == 'web' else 'at no restored copy'}", looks == (copies if server == "web" else set()))
        sends = any(action.startswith("ses:") for one in may for action in listed(one["Action"]))
        ask(f"the {server} server {'sends' if server == 'web' else 'sends no'} email", sends == (server == "web"))


def tags(one):
    return {tag["Key"]: tag["Value"] for tag in one.get("Tags", [])}


def listed(one):
    return [one] if isinstance(one, str) else one


def ask_database(rds, ec2, standby):
    one = rds.describe_db_instances()["DBInstances"][0]
    ask("PostgreSQL 16, with a standby as asked", one["Engine"] == "postgres" and one["EngineVersion"].startswith("16") and one["MultiAZ"] == standby)
    ask("D-125: the database goes back to any minute of 35 days", one["BackupRetentionPeriod"] == 35)
    ask("the database is encrypted, and nobody deletes it by mistake", one["StorageEncrypted"] and one["DeletionProtection"])
    subnets = [subnet["SubnetIdentifier"] for subnet in one["DBSubnetGroup"]["Subnets"]]
    tables = ec2.describe_route_tables(Filters=[{"Name": "association.subnet-id", "Values": subnets}])["RouteTables"]
    ways = {route.get("GatewayId") for table in tables for route in table["Routes"]}
    ask("the database has no address outside and no way there", not one["PubliclyAccessible"] and len(subnets) == 2 and ways == {"local"})
    group = one["DBParameterGroups"][0]["DBParameterGroupName"]
    found = {
        setting["ParameterName"]: setting.get("ParameterValue")
        for page in rds.get_paginator("describe_db_parameters").paginate(DBParameterGroupName=group)
        for setting in page["Parameters"]
    }
    ask("it takes only encrypted connections", found.get("rds.force_ssl") == "1")
    ask(
        "its log leaves out what people search for",
        (found.get("log_parameter_max_length"), found.get("log_parameter_max_length_on_error")) == ("0", "0"),
    )


def ask_what_is_done_by_hand(site, environment):
    """W11.7, D-223. That the settings write it down is what
    scripts/database-audit.sh tries; here, that the database has them, that
    what it writes leaves it, and that we are told."""
    one = site("rds").describe_db_instances()["DBInstances"][0]
    group = one["DBParameterGroups"][0]["DBParameterGroupName"]
    has = {
        setting["ParameterName"]: setting.get("ParameterValue")
        for page in site("rds").get_paginator("describe_db_parameters").paginate(DBParameterGroupName=group)
        for setting in page["Parameters"]
    }
    wanted = json.loads((ROOT / "infrastructure/site/database.json").read_text())
    ask("the database has every setting scripts/database-audit.sh tries", wanted.items() <= has.items())
    logs = site("logs").describe_log_groups()["logGroups"]
    kept = [(log["logGroupName"], log.get("retentionInDays")) for log in logs]
    ask(
        "what the database writes down leaves it, for two years",
        one.get("EnabledCloudwatchLogsExports") == ["postgresql"] and kept == [(f"/aws/rds/instance/{one['DBInstanceIdentifier']}/postgresql", 731)],
    )
    chosen = site("logs").describe_metric_filters()["metricFilters"][0]
    words = re.findall(r'(-?)"([^"]+)"', chosen["filterPattern"])
    counts = lambda who: all((word in f"LOG:  connection authorized: user={who} database=recordant") != bool(not_) for not_, word in words)  # noqa: E731
    ask(
        "someone who signs in to the database by hand is counted, and the app, the worker and AWS are not",
        [counts(who) for who in ("administrator", "recordant_owner", "recordant_apprentice", "recordant_app", "recordant_worker", "rdsadmin")]
        == [True] * 3 + [False] * 3,
    )
    alarm = site("cloudwatch").describe_alarms(AlarmNames=[f"recordant-{environment}-database-by-hand"])["MetricAlarms"]
    metric = chosen["metricTransformations"][0]
    ask(
        "and we are told at once",
        [(one["Namespace"], one["MetricName"], one["Threshold"], one["EvaluationPeriods"], [to.rsplit(":", 1)[-1] for to in one["AlarmActions"]]) for one in alarm]
        == [(metric["metricNamespace"], metric["metricName"], 0, 1, [f"recordant-{environment}-trouble"])],
    )


def ask_storage(s3, environment, locks):
    """That each bucket is as scripts/storage_layout.py says."""
    for name, rules in storage_layout.BUCKETS.items():
        bucket = f"{name}-{environment}-{SITE}"
        shut = s3.get_public_access_block(Bucket=bucket)["PublicAccessBlockConfiguration"]
        policy = json.loads(s3.get_bucket_policy(Bucket=bucket)["Policy"])["Statement"]
        encrypted = s3.get_bucket_encryption(Bucket=bucket)["ServerSideEncryptionConfiguration"]["Rules"]
        versions = s3.get_bucket_versioning(Bucket=bucket).get("Status") == "Enabled"
        kept = plain(s3.get_bucket_lifecycle_configuration(Bucket=bucket)["Rules"])
        ask(
            f"{name}: closed, encrypted, cleaned up and with old versions as the layout says",
            all(shut.values())
            and len(shut) == 4
            # What the mail service may put there is asked in ask_who_is_told (W10.4).
            and sorted(one["Effect"] for one in policy) == (["Allow", "Deny"] if rules.get("mail") else ["Deny"])
            and len(encrypted) == 1
            and versions == bool(rules.get("versions"))
            and kept == plain(storage_layout.lifecycle(rules)),
        )
        if lock := rules.get("lock"):
            found = s3.get_object_lock_configuration(Bucket=bucket)["ObjectLockConfiguration"]["Rule"]["DefaultRetention"]
            wanted = {"Mode": "COMPLIANCE", **({"Days": locks} if locks else lock)}
            ask(f"D-125: {name}: nobody removes a file early ({found})", {k: v for k, v in found.items() if v} == wanted)
        if rules.get("holds"):
            found = s3.get_object_lock_configuration(Bucket=bucket)["ObjectLockConfiguration"]
            ask(f"D-235: {name}: a file can be put on legal hold, and none is locked without", (found["ObjectLockEnabled"], found.get("Rule")) == ("Enabled", None))
        if rules.get("browser"):
            allowed = s3.get_bucket_cors(Bucket=bucket)["CORSRules"]
            ask(
                f"{name}: a browser sends files there from our own address alone",
                [(one["AllowedOrigins"], one["AllowedMethods"]) for one in allowed] == [([f"https://{PRIVATE['host']}"], ["PUT"])],
            )


def plain(rules):
    """Lifecycle rules in one form, whoever wrote them."""
    return sorted(json.dumps({key: value for key, value in rule.items() if key != "Filter"}, sort_keys=True) for rule in rules)


def ask_keys(iam, environment):
    wanted = {f"recordant-{environment}-{key}": may for key, may in storage_layout.KEYS.items()}
    ask("the owners of keys are those of the layout", {one["UserName"] for one in iam.list_users()["Users"]} == set(wanted))
    for user, may in wanted.items():
        renamed = json.dumps(storage_layout.policy(may))
        for name in storage_layout.BUCKETS:
            renamed = renamed.replace(f":::{name}", f":::{name}-{environment}-{SITE}")
        names = iam.list_user_policies(UserName=user)["PolicyNames"]
        found = [iam.get_user_policy(UserName=user, PolicyName=name)["PolicyDocument"]["Statement"] for name in names]
        ask(
            f"{user} may do what the layout says and no more",
            found == [json.loads(renamed)["Statement"]]
            and not iam.list_attached_user_policies(UserName=user)["AttachedPolicies"]
            and not iam.list_access_keys(UserName=user)["AccessKeyMetadata"],
        )


def ask_the_way_in(elb, waf):
    balancer = elb.describe_load_balancers()["LoadBalancers"][0]["LoadBalancerArn"]
    ways = {one["Port"]: one for one in elb.describe_listeners(LoadBalancerArn=balancer)["Listeners"]}
    ask(
        "only TLS 1.2 and later, and http leads there",
        set(ways) == {80, 443}
        and ways[443]["SslPolicy"] == "ELBSecurityPolicy-TLS13-1-2-2021-06"
        and ways[80]["DefaultActions"][0]["RedirectConfig"]["Protocol"] == "HTTPS",
    )
    rules = elb.describe_rules(ListenerArn=ways[443]["ListenerArn"])["Rules"]
    ask(
        "another name than ours is refused",
        [one["Type"] for one in ways[443]["DefaultActions"]] == ["fixed-response"]
        and [one["Conditions"][0]["HostHeaderConfig"]["Values"] for one in rules if one["Conditions"]] == [[PRIVATE["host"]]],
    )
    wall = waf.get_web_acl_for_resource(ResourceArn=balancer).get("WebACL", {})
    ask("a firewall is before it, with a limit for each address", any("RateBasedStatement" in one["Statement"] for one in wall.get("Rules", [])))
    ask("it keeps no sample of requests", not any(one["VisibilityConfig"]["SampledRequestsEnabled"] for one in wall.get("Rules", [])))


def ask_copies(site, far, planned, planned_far, environment, locks):
    """D-080, D-081, D-100: in another region and another account."""
    plan = site("backup").list_backup_plans()["BackupPlansList"][0]["BackupPlanId"]
    rules = site("backup").get_backup_plan(BackupPlanId=plan)["BackupPlan"]["Rules"]
    vault = far("backup").describe_backup_vault(BackupVaultName=f"recordant-{environment}")
    where = {(copy["DestinationBackupVaultArn"], copy["Lifecycle"]["DeleteAfterDays"]) for one in rules for copy in one["CopyActions"]}
    ask(
        "D-125: a copy each day for 35 days and each month for 120, in another region and account",
        where == {(vault["BackupVaultArn"], 35), (vault["BackupVaultArn"], 120)}
        and REGION not in vault["BackupVaultArn"]
        and SITE not in vault["BackupVaultArn"],
    )
    lock = planned_far["aws_backup_vault_lock_configuration.copies"]
    ask(
        "D-125: that vault is locked, for good in production",
        (lock["min_retention_days"], lock["max_retention_days"]) == (35, 120)
        and lock["changeable_for_days"] == (3 if environment == "production" else None),
    )
    policy = json.loads(planned_far["aws_backup_vault_policy.copies"]["policy"])["Statement"]
    ask(
        "only the site's account sends copies there, and it can do nothing else",
        [(one["Principal"], one["Action"]) for one in policy]
        == [({"AWS": f"arn:aws:iam::{SITE}:root"}, "backup:CopyIntoBackupVault")],
    )
    copied = {
        f"arn:aws:rds:{REGION}:{SITE}:db:recordant-{environment}",
        f"arn:aws:s3:::recordant-originals-{environment}-{SITE}",
    }
    chosen = planned["aws_backup_selection.here"]
    ask("the database and the Original files are copied", set(chosen.get("resources") or copied) == copied)
    ask_restores(planned, environment)
    for name in ("recordant-digests", "recordant-ledger"):
        here, there = f"{name}-{environment}-{SITE}", f"{name}-{environment}-{BACKUP}"
        rules = site("s3").get_bucket_replication(Bucket=here)["ReplicationConfiguration"]["Rules"]
        written = planned[f'aws_s3_bucket_replication_configuration.copies["{name}"]']
        kept = far("s3").get_object_lock_configuration(Bucket=there)["ObjectLockConfiguration"]["Rule"]["DefaultRetention"]
        layout = {"Days": locks} if locks else storage_layout.BUCKETS[name]["lock"]
        ask(
            f"{name} is copied there and locked, and a deletion is not copied",
            [one["Destination"]["Bucket"] for one in rules] == [f"arn:aws:s3:::{there}"]
            # The stand-in says so of deletions whatever it was told.
            and [marks["status"] for one in written["rule"] for marks in one["delete_marker_replication"]] == ["Disabled"]
            and {k: v for k, v in kept.items() if v} == {"Mode": "COMPLIANCE", **layout}
            and all(far("s3").get_public_access_block(Bucket=there)["PublicAccessBlockConfiguration"].values()),
        )


def ask_restores(planned, environment):
    """D-085, D-255: each month what comes back is looked at."""
    plan = planned["aws_backup_restore_testing_plan.monthly"]
    of = {one: planned[f"aws_backup_restore_testing_selection.{one}"] for one in ("database", "files")}
    ask(
        "D-085: each month AWS restores the newest copy of the database and of the files",
        re.fullmatch(r"cron\(0 \d+ \d+ \* \? \*\)", plan["schedule_expression"]) is not None
        and plan["recovery_point_selection"][0]["algorithm"] == "LATEST_WITHIN_WINDOW"
        and [of[one]["protected_resource_type"] for one in of] == ["RDS", "S3"]
        # AWS takes no hyphen in this name.
        and re.fullmatch(r"\w{1,50}", plan["name"]) is not None,
    )
    ask("and keeps each for as long as our look at it may take", all(one["validation_window_hours"] == 6 for one in of.values()))
    where = of["database"]["restore_metadata_overrides"] or {}
    ask("the restored database is no more open than the real one", where.get("publiclyAccessible", "false") == "false")


def ask_who_is_told(site, planned, environment):
    trail = site("cloudtrail").describe_trails()["trailList"][0]
    ask("what is done in the account is written down, in every region", trail["IsMultiRegionTrail"] and trail["LogFileValidationEnabled"])
    mode = site("s3").get_object_lock_configuration(Bucket=trail["S3BucketName"])["ObjectLockConfiguration"]["Rule"]["DefaultRetention"]["Mode"]
    ask("and nobody changes what is written", mode == "COMPLIANCE")
    for region, topic in ((REGION, "trouble"), ("us-east-1", "down")):
        told = site("sns", region).list_subscriptions()["Subscriptions"]
        ask(
            f"we are told of what is wrong ({topic})",
            [(one["Endpoint"], one["TopicArn"].rsplit(":", 1)[-1]) for one in told] == [(PRIVATE["told"][0], f"recordant-{environment}-{topic}")],
        )
    group = planned["aws_cloudwatch_log_group.database"]
    ask("nobody deletes by mistake what the database wrote down", group["deletion_protection_enabled"])
    records = {one.get("name"): one.get("records") for address, one in planned.items() if address.startswith("aws_route53_record")}
    ask(
        "another who writes emails in our name is refused",
        records[f"_dmarc.{PRIVATE['domain']}"][0].startswith("v=DMARC1; p=reject")
        and all(records[name][0].endswith(" -all") for name in (PRIVATE["domain"], f"mail.{PRIVATE['domain']}"))
        and len([one for one in planned if one.startswith("aws_route53_record.dkim[")]) == 3,
    )
    scans = f"in.{PRIVATE['domain']}"
    rules = site("ses").describe_active_receipt_rule_set()
    (rule,) = rules["Rules"]
    kept = rule["Actions"][0]["S3Action"]
    ask(
        "mail to the addresses for scans goes to its bucket, encrypted on its way",
        rule["Enabled"] and rule["Recipients"] == [scans] and rule["TlsPolicy"] == "Require" and rule["ScanEnabled"]
        and (kept["BucketName"], kept["ObjectKeyPrefix"]) == (f"recordant-mail-{environment}-{PRIVATE['account']}", "arrived/")
        and planned["aws_route53_record.scans[0]"]["records"] == [f"10 inbound-smtp.{REGION}.amazonaws.com"],
    )
    may = json.loads(site("s3").get_bucket_policy(Bucket=kept["BucketName"])["Policy"])["Statement"]
    (puts,) = [one for one in may if one["Effect"] == "Allow"]
    ask(
        "and nobody but that rule puts anything there",
        puts["Principal"] == {"Service": "ses.amazonaws.com"}
        and puts["Action"] == "s3:PutObject"
        and puts["Condition"]["StringEquals"]["AWS:SourceArn"].endswith(f":receipt-rule-set/{rules['Metadata']['Name']}:receipt-rule/{rule['Name']}"),
    )
    ask("and of what it costs", len(planned["aws_budgets_budget.month"]["notification"]) == 3)


def main():
    environment = sys.argv[1] if len(sys.argv) == 2 else ""
    if environment not in ("staging", "production"):
        sys.exit(__doc__)
    with tempfile.TemporaryDirectory() as folder:
        work = pathlib.Path(folder)
        shutil.copytree(ROOT / "infrastructure/server", work / "infrastructure/server")
        log = open(work / "stand-in.log", "w")
        server, endpoint = start(log)
        try:

            def clients(keys):
                return lambda service, region=REGION: boto3.client(
                    service,
                    endpoint_url=endpoint,
                    region_name=region,
                    aws_access_key_id=keys[0],
                    aws_secret_access_key=keys[1],
                    aws_session_token=keys[2] or None,
                )

            near = ("site", "site", "")
            site = clients(near)
            role = f"arn:aws:iam::{BACKUP}:role/backup"
            given = site("sts").assume_role(RoleArn=role, RoleSessionName="backup")["Credentials"]
            keys = (given["AccessKeyId"], given["SecretAccessKey"], given["SessionToken"])
            # AWS says there which system image is the newest.
            image = site("ec2").describe_images(Owners=["099720109477"])["Images"][0]["ImageId"]
            site("ssm").put_parameter(Name=IMAGE, Value=image, Type="String", Overwrite=True)

            planned_far, far_state = apply(work, "backup", environment, keys, endpoint)
            planned, state = apply(work, "site", environment, near, endpoint)
            there = planned_far["aws_backup_vault.copies"]["region"]
            far = lambda service: clients(keys)(service, there)  # noqa: E731
            locks = 1 if environment == "staging" else None

            ask_who_reaches_whom(site("ec2"))
            ask_servers(site("ec2"), site("iam"), environment)
            ask_database(site("rds"), site("ec2"), standby=False)
            ask_what_is_done_by_hand(site, environment)
            ask_storage(site("s3"), environment, locks)
            ask_keys(site("iam"), environment)
            ask_the_way_in(site("elbv2"), site("wafv2"))
            ask_copies(site, far, planned, planned_far, environment, locks)
            ask_who_is_told(site, planned, environment)
            secret = {
                name
                for one in json.loads(state)["resources"] + json.loads(far_state)["resources"]
                for made in one["instances"]
                for name, value in made["attributes"].items()
                if value and ("password" in name or "secret" in name or "private_key" in name) and "manage" not in name and not name.startswith("master_user_secret")
            }
            ask(f"no password and no key is in the record of what was made {sorted(secret)}", not secret and "aws_iam_access_key" not in state)
        finally:
            server.terminate()
            log.close()
    if faults:
        sys.exit(f"infrastructure: {len(faults)} not as they should be in {environment}")
    print(f"infrastructure: {environment} is as it should be on the stand-in")


if __name__ == "__main__":
    main()

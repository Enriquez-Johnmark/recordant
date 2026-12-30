# The web servers and the processing server (D-077, D-189): each with rights
# of its own, and nobody gets in but through AWS's Session Manager, which
# asks who they are and writes down that they were there.

data "aws_ssm_parameter" "image" {
  name = var.image
}

# The releases: what we built, for the servers to fetch.
resource "aws_s3_bucket" "releases" {
  bucket = "${local.name}-releases-${var.account}"
}

resource "aws_s3_bucket_public_access_block" "releases" {
  bucket                  = aws_s3_bucket.releases.id
  block_public_acls       = true
  ignore_public_acls      = true
  block_public_policy     = true
  restrict_public_buckets = true
}

resource "aws_s3_bucket_versioning" "releases" {
  bucket = aws_s3_bucket.releases.id

  versioning_configuration {
    status = "Enabled"
  }
}

locals {
  # Where a server's settings are: one for each line of its .env, encrypted.
  settings = { for server in keys(local.servers) : server => "/recordant/${var.environment}/${server}" }

  # What a new server does by itself: it puts the current release on itself.
  first_start = { for server in keys(local.servers) : server => templatefile("${path.module}/../server/first-start.sh", {
    server   = server
    region   = var.region
    settings = local.settings[server]
    releases = aws_s3_bucket.releases.id
    update   = file("${path.module}/../server/update.py")
  }) }
}

data "aws_iam_policy_document" "is_a_server" {
  statement {
    actions = ["sts:AssumeRole"]

    principals {
      type        = "Service"
      identifiers = ["ec2.amazonaws.com"]
    }
  }
}

resource "aws_iam_role" "server" {
  for_each           = local.servers
  name               = "${local.name}-${each.key}"
  assume_role_policy = data.aws_iam_policy_document.is_a_server.json
}

resource "aws_iam_instance_profile" "server" {
  for_each = local.servers
  name     = "${local.name}-${each.key}"
  role     = aws_iam_role.server[each.key].name
}

# AWS's own policy for a server, AmazonSSMManagedInstanceCore, would let each
# read every setting there is: the worker those of the web server, with the
# key that opens people's sessions. So this one names what it needs.
data "aws_iam_policy_document" "server" {
  for_each = local.servers

  statement {
    sid = "SessionManager"
    actions = [
      "ec2messages:AcknowledgeMessage",
      "ec2messages:DeleteMessage",
      "ec2messages:FailMessage",
      "ec2messages:GetEndpoint",
      "ec2messages:GetMessages",
      "ec2messages:SendReply",
      "ssm:ListAssociations",
      "ssm:ListInstanceAssociations",
      "ssm:UpdateInstanceInformation",
      "ssmmessages:CreateControlChannel",
      "ssmmessages:CreateDataChannel",
      "ssmmessages:OpenControlChannel",
      "ssmmessages:OpenDataChannel",
    ]
    resources = ["*"]
  }

  statement {
    sid       = "ItsOwnSettings"
    actions   = ["ssm:GetParametersByPath"]
    resources = ["arn:aws:ssm:${var.region}:${var.account}:parameter${local.settings[each.key]}"]
  }

  statement {
    sid       = "OpenThem"
    actions   = ["kms:Decrypt"]
    resources = [aws_kms_key.data.arn]

    condition {
      test     = "StringLike"
      variable = "kms:EncryptionContext:PARAMETER_ARN"
      values   = ["arn:aws:ssm:${var.region}:${var.account}:parameter${local.settings[each.key]}/*"]
    }
  }

  statement {
    sid       = "Releases"
    actions   = ["s3:GetObject"]
    resources = ["${aws_s3_bucket.releases.arn}/*"]
  }

  # It looks at the copies AWS restores each month to see whether a backup
  # comes back (W7.5): at those, and at no real one.
  dynamic "statement" {
    for_each = each.key == "web" ? [1] : []
    content {
      sid       = "RestoredCopies"
      actions   = ["backup:ListRestoreJobs", "backup:PutRestoreValidationResult"]
      resources = ["*"]
    }
  }

  dynamic "statement" {
    for_each = each.key == "web" ? [1] : []
    content {
      sid     = "WhatIsInThem"
      actions = ["rds:DescribeDBInstances", "s3:GetObject"]
      resources = [
        "arn:aws:rds:${var.region}:${var.account}:db:awsbackup-restore-test-*",
        "arn:aws:s3:::awsbackup-restore-test-*/*",
      ]
    }
  }

  # Only the web server sends email (D-189), and only as us.
  dynamic "statement" {
    for_each = each.key == "web" ? [1] : []
    content {
      sid       = "Email"
      actions   = ["ses:SendEmail", "ses:SendRawEmail"]
      resources = ["*"]

      condition {
        test     = "StringEquals"
        variable = "ses:FromAddress"
        values   = ["no-reply@${var.domain}"]
      }
    }
  }
}

resource "aws_iam_role_policy" "server" {
  for_each = local.servers
  name     = "server"
  role     = aws_iam_role.server[each.key].id
  policy   = data.aws_iam_policy_document.server[each.key].json
}

resource "aws_instance" "web" {
  count                       = var.web_servers
  ami                         = data.aws_ssm_parameter.image.value
  instance_type               = var.web_type
  subnet_id                   = aws_subnet.servers[count.index % 2].id
  vpc_security_group_ids      = [aws_security_group.web.id]
  iam_instance_profile        = aws_iam_instance_profile.server["web"].name
  associate_public_ip_address = true
  user_data                   = local.first_start["web"]
  tags                        = { Name = "${local.name}-web-${count.index + 1}", Server = "web" }

  # A program tricked into asking for the server's rights gets none. The
  # worker's own user may not ask at all (infrastructure/server/no-rights.conf).
  metadata_options {
    http_endpoint               = "enabled"
    http_tokens                 = "required"
    http_put_response_hop_limit = 1
  }

  root_block_device {
    volume_type = "gp3"
    volume_size = 20
    encrypted   = true
    kms_key_id  = aws_kms_key.data.arn
  }

  lifecycle {
    # A newer system image comes with a new server, when we decide it. A
    # server that is there gets a change of its set-up with a release.
    ignore_changes = [ami, user_data]
  }
}

resource "aws_instance" "worker" {
  ami                         = data.aws_ssm_parameter.image.value
  instance_type               = var.worker_type
  subnet_id                   = aws_subnet.servers[0].id
  vpc_security_group_ids      = [aws_security_group.worker.id]
  iam_instance_profile        = aws_iam_instance_profile.server["worker"].name
  associate_public_ip_address = true
  user_data                   = local.first_start["worker"]
  tags                        = { Name = "${local.name}-worker", Server = "worker" }

  metadata_options {
    http_endpoint               = "enabled"
    http_tokens                 = "required"
    http_put_response_hop_limit = 1
  }

  # Files of up to 2 GB are unpacked here, and the images of the tools take
  # some 10 GB.
  root_block_device {
    volume_type = "gp3"
    volume_size = 80
    encrypted   = true
    kms_key_id  = aws_kms_key.data.arn
  }

  lifecycle {
    ignore_changes = [ami, user_data]
  }
}

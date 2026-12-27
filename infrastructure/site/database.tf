# PostgreSQL, looked after by AWS (D-121, D-125).

resource "aws_kms_key" "data" {
  description             = "The database, the servers' disks and their settings"
  enable_key_rotation     = true
  deletion_window_in_days = 30
  policy                  = data.aws_iam_policy_document.data_key.json
}

resource "aws_kms_alias" "data" {
  name          = "alias/${local.name}"
  target_key_id = aws_kms_key.data.key_id
}

# The backup account may open what is copied to it: a copy made with AWS's own
# key could not leave this account.
data "aws_iam_policy_document" "data_key" {
  statement {
    sid       = "ThisAccount"
    actions   = ["kms:*"]
    resources = ["*"]

    principals {
      type        = "AWS"
      identifiers = ["arn:aws:iam::${var.account}:root"]
    }
  }

  statement {
    sid = "CopiesToTheBackupAccount"
    actions = [
      "kms:Decrypt",
      "kms:DescribeKey",
      "kms:Encrypt",
      "kms:GenerateDataKey*",
      "kms:ReEncrypt*",
    ]
    resources = ["*"]

    principals {
      type        = "AWS"
      identifiers = ["arn:aws:iam::${var.backup_account}:root"]
    }
  }

  statement {
    sid       = "CopiesToTheBackupAccountByAws"
    actions   = ["kms:CreateGrant", "kms:ListGrants", "kms:RevokeGrant"]
    resources = ["*"]

    principals {
      type        = "AWS"
      identifiers = ["arn:aws:iam::${var.backup_account}:root"]
    }
    condition {
      test     = "Bool"
      variable = "kms:GrantIsForAWSResource"
      values   = ["true"]
    }
  }
}

resource "aws_db_subnet_group" "here" {
  name       = local.name
  subnet_ids = aws_subnet.database[*].id
}

resource "aws_db_parameter_group" "here" {
  name_prefix = "${local.name}-"
  family      = "postgres16"

  lifecycle {
    create_before_destroy = true
  }

  # Only encrypted connections.
  parameter {
    name  = "rds.force_ssl"
    value = "1"
  }

  # A statement in the log leaves out its values: names, and what people
  # search for (D-067, D-205).
  dynamic "parameter" {
    for_each = ["log_parameter_max_length", "log_parameter_max_length_on_error"]
    content {
      name  = parameter.value
      value = "0"
    }
  }
}

resource "aws_db_instance" "here" {
  identifier     = local.name
  engine         = "postgres"
  engine_version = "16"
  instance_class = var.database_type
  multi_az       = var.standby

  allocated_storage     = var.database_gb
  max_allocated_storage = var.database_gb * 4
  storage_type          = "gp3"
  storage_encrypted     = true
  kms_key_id            = aws_kms_key.data.arn

  # The administrator, for database/provision.sql alone. AWS makes the
  # password and keeps it, so it is never in this code or its record.
  username                      = "administrator"
  manage_master_user_password   = true
  master_user_secret_kms_key_id = aws_kms_key.data.key_id

  db_subnet_group_name   = aws_db_subnet_group.here.name
  vpc_security_group_ids = [aws_security_group.database.id]
  publicly_accessible    = false
  parameter_group_name   = aws_db_parameter_group.here.name
  ca_cert_identifier     = "rds-ca-rsa2048-g1"

  # To any minute of the last 35 days (D-081). 02:00 in Manila.
  backup_retention_period = 35
  backup_window           = "18:00-18:30"
  copy_tags_to_snapshot   = true

  # Sunday at 03:00 in Manila.
  maintenance_window         = "sat:19:00-sat:19:30"
  auto_minor_version_upgrade = true

  deletion_protection       = true
  skip_final_snapshot       = false
  final_snapshot_identifier = "${local.name}-last"

  lifecycle {
    prevent_destroy = true
  }
}

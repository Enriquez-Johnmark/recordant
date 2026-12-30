# The daily copies (D-080, D-081, W7.5): the database and the Original files,
# each day, kept here for a week as the way there, and in the backup account,
# in another region and locked, for 35 days; the first of each month for 120.

resource "aws_backup_vault" "here" {
  name        = local.name
  kms_key_arn = aws_kms_key.data.arn
}

locals {
  far_vault = "arn:aws:backup:${var.backup_region}:${var.backup_account}:backup-vault:recordant-${var.environment}"
}

resource "aws_backup_plan" "here" {
  name = local.name

  # 01:00 in Manila.
  rule {
    rule_name         = "daily"
    target_vault_name = aws_backup_vault.here.name
    schedule          = "cron(0 17 * * ? *)"
    start_window      = 60
    completion_window = 480

    lifecycle {
      delete_after = 7
    }

    copy_action {
      destination_vault_arn = local.far_vault
      lifecycle {
        delete_after = 35
      }
    }
  }

  rule {
    rule_name         = "monthly"
    target_vault_name = aws_backup_vault.here.name
    schedule          = "cron(0 20 1 * ? *)"
    start_window      = 60
    completion_window = 480

    lifecycle {
      delete_after = 7
    }

    copy_action {
      destination_vault_arn = local.far_vault
      lifecycle {
        delete_after = 120
      }
    }
  }
}

data "aws_iam_policy_document" "is_backup" {
  statement {
    actions = ["sts:AssumeRole"]

    principals {
      type        = "Service"
      identifiers = ["backup.amazonaws.com"]
    }
  }
}

resource "aws_iam_role" "backup" {
  name               = "${local.name}-backup"
  assume_role_policy = data.aws_iam_policy_document.is_backup.json
}

resource "aws_iam_role_policy_attachment" "backup" {
  for_each = toset([
    "arn:aws:iam::aws:policy/service-role/AWSBackupServiceRolePolicyForBackup",
    "arn:aws:iam::aws:policy/AWSBackupServiceRolePolicyForS3Backup",
  ])
  role       = aws_iam_role.backup.name
  policy_arn = each.value
}

resource "aws_backup_selection" "here" {
  name         = "records"
  plan_id      = aws_backup_plan.here.id
  iam_role_arn = aws_iam_role.backup.arn
  resources    = [aws_db_instance.here.arn, aws_s3_bucket.ours["recordant-originals"].arn]
}

# Whether they come back (D-085, W7.5): on the 3rd of each month at 03:00 in
# Manila AWS restores the newest copy of each beside the real one, the web
# server looks at both (infrastructure/server/restore-check.py), and AWS
# deletes them.
resource "aws_backup_restore_testing_plan" "monthly" {
  name                = replace(local.name, "-", "_")
  schedule_expression = "cron(0 19 2 * ? *)"
  start_window_hours  = 1

  recovery_point_selection {
    algorithm             = "LATEST_WITHIN_WINDOW"
    include_vaults        = [aws_backup_vault.here.arn]
    recovery_point_types  = ["SNAPSHOT"]
    selection_window_days = 3
  }
}

resource "aws_iam_role" "restore" {
  name               = "${local.name}-restore"
  assume_role_policy = data.aws_iam_policy_document.is_backup.json
}

resource "aws_iam_role_policy_attachment" "restore" {
  for_each = toset([
    "arn:aws:iam::aws:policy/service-role/AWSBackupServiceRolePolicyForRestores",
    "arn:aws:iam::aws:policy/AWSBackupServiceRolePolicyForS3Restore",
  ])
  role       = aws_iam_role.restore.name
  policy_arn = each.value
}

# Where the real one is, so that the web server reaches it and nobody else.
resource "aws_backup_restore_testing_selection" "database" {
  name                      = "database"
  restore_testing_plan_name = aws_backup_restore_testing_plan.monthly.name
  protected_resource_type   = "RDS"
  protected_resource_arns   = [aws_db_instance.here.arn]
  iam_role_arn              = aws_iam_role.restore.arn
  validation_window_hours   = 6

  restore_metadata_overrides = {
    dbSubnetGroupName    = aws_db_subnet_group.here.name
    dbParameterGroupName = aws_db_parameter_group.here.name
    vpcSecurityGroupIds  = jsonencode([aws_security_group.database.id])
    publiclyAccessible   = "false"
    multiAz              = "false"
  }
}

resource "aws_backup_restore_testing_selection" "files" {
  name                      = "files"
  restore_testing_plan_name = aws_backup_restore_testing_plan.monthly.name
  protected_resource_type   = "S3"
  protected_resource_arns   = [aws_s3_bucket.ours["recordant-originals"].arn]
  iam_role_arn              = aws_iam_role.restore.arn
  validation_window_hours   = 6
}

# A copy that failed is told the same hour.
resource "aws_cloudwatch_event_rule" "backup" {
  name = "${local.name}-backup-failed"
  event_pattern = jsonencode({
    source      = ["aws.backup"]
    detail-type = ["Backup Job State Change", "Copy Job State Change"]
    detail      = { state = ["ABORTED", "EXPIRED", "FAILED", "PARTIAL"] }
  })
}

resource "aws_cloudwatch_event_target" "backup" {
  rule = aws_cloudwatch_event_rule.backup.name
  arn  = aws_sns_topic.trouble.arn
}

data "aws_iam_policy_document" "trouble" {
  statement {
    actions   = ["sns:Publish"]
    resources = [aws_sns_topic.trouble.arn]

    principals {
      type        = "Service"
      identifiers = ["events.amazonaws.com"]
    }
  }

  statement {
    actions   = ["sns:Publish"]
    resources = [aws_sns_topic.trouble.arn]

    principals {
      type        = "Service"
      identifiers = ["cloudwatch.amazonaws.com"]
    }
    condition {
      test     = "StringEquals"
      variable = "aws:SourceAccount"
      values   = [var.account]
    }
  }
}

resource "aws_sns_topic_policy" "trouble" {
  arn    = aws_sns_topic.trouble.arn
  policy = data.aws_iam_policy_document.trouble.json
}

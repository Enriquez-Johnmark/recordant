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

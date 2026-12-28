# Who tells us when AWS itself, or something our own alerts cannot see, is in
# trouble (W7.6, D-208), and what is written down of who did what here.

resource "aws_sns_topic" "trouble" {
  name = "${local.name}-trouble"
}

resource "aws_sns_topic_subscription" "trouble" {
  for_each  = toset(var.told)
  topic_arn = aws_sns_topic.trouble.arn
  protocol  = "email"
  endpoint  = each.value
}

# Our own alerts see the servers' disks; the database's is AWS's.
resource "aws_cloudwatch_metric_alarm" "database_disk" {
  alarm_name          = "${local.name}-database-disk"
  alarm_description   = "Less than a fifth of the database's disk is free."
  namespace           = "AWS/RDS"
  metric_name         = "FreeStorageSpace"
  dimensions          = { DBInstanceIdentifier = aws_db_instance.here.identifier }
  statistic           = "Minimum"
  period              = 300
  evaluation_periods  = 3
  comparison_operator = "LessThanThreshold"
  threshold           = var.database_gb * 1024 * 1024 * 1024 / 5
  alarm_actions       = [aws_sns_topic.trouble.arn]
  ok_actions          = [aws_sns_topic.trouble.arn]
}

resource "aws_cloudwatch_metric_alarm" "database_busy" {
  alarm_name          = "${local.name}-database-busy"
  alarm_description   = "The database's processors were busy for half an hour."
  namespace           = "AWS/RDS"
  metric_name         = "CPUUtilization"
  dimensions          = { DBInstanceIdentifier = aws_db_instance.here.identifier }
  statistic           = "Average"
  period              = 300
  evaluation_periods  = 6
  comparison_operator = "GreaterThanThreshold"
  threshold           = 85
  alarm_actions       = [aws_sns_topic.trouble.arn]
  ok_actions          = [aws_sns_topic.trouble.arn]
}

# Someone signed in to the database by hand (W11.7, D-223). The app, the
# worker and AWS itself do so all day; a migration is by hand too.
resource "aws_cloudwatch_log_metric_filter" "database_by_hand" {
  name           = "${local.name}-database-by-hand"
  log_group_name = aws_cloudwatch_log_group.database.name
  pattern        = "\"connection authorized\" -\"user=recordant_app \" -\"user=recordant_worker \" -\"user=rdsadmin \""

  metric_transformation {
    name      = "DatabaseByHand"
    namespace = local.name
    value     = "1"
  }
}

resource "aws_cloudwatch_metric_alarm" "database_by_hand" {
  alarm_name          = "${local.name}-database-by-hand"
  alarm_description   = "Someone signed in to the database by hand. Expected during a migration; what was done is in the log group ${aws_cloudwatch_log_group.database.name}."
  namespace           = local.name
  metric_name         = aws_cloudwatch_log_metric_filter.database_by_hand.metric_transformation[0].name
  statistic           = "Sum"
  period              = 300
  evaluation_periods  = 1
  comparison_operator = "GreaterThanThreshold"
  threshold           = 0
  treat_missing_data  = "notBreaching"
  alarm_actions       = [aws_sns_topic.trouble.arn]
}

# The monitor outside (docs/planning/ON-CALL.md): from several countries, it
# asks whether Recordant works. Its numbers are in Virginia alone, so what
# tells us of it is there too.
resource "aws_route53_health_check" "works" {
  fqdn              = var.host
  type              = "HTTPS_STR_MATCH"
  resource_path     = "/health"
  search_string     = "ok"
  port              = 443
  request_interval  = 30
  failure_threshold = 3
  tags              = { Name = local.name }
}

resource "aws_sns_topic" "down" {
  provider = aws.health
  name     = "${local.name}-down"
}

resource "aws_sns_topic_subscription" "down" {
  provider  = aws.health
  for_each  = toset(var.told)
  topic_arn = aws_sns_topic.down.arn
  protocol  = "email"
  endpoint  = each.value
}

resource "aws_cloudwatch_metric_alarm" "down" {
  provider            = aws.health
  alarm_name          = "${local.name}-down"
  alarm_description   = "https://${var.host}/health does not say ok."
  namespace           = "AWS/Route53"
  metric_name         = "HealthCheckStatus"
  dimensions          = { HealthCheckId = aws_route53_health_check.works.id }
  statistic           = "Minimum"
  period              = 60
  evaluation_periods  = 2
  comparison_operator = "LessThanThreshold"
  threshold           = 1
  treat_missing_data  = "breaching"
  alarm_actions       = [aws_sns_topic.down.arn]
  ok_actions          = [aws_sns_topic.down.arn]
}

# What it costs. AWS stops nothing at the limit; it tells us.
resource "aws_budgets_budget" "month" {
  name         = local.name
  budget_type  = "COST"
  limit_amount = tostring(var.budget)
  limit_unit   = "USD"
  time_unit    = "MONTHLY"

  dynamic "notification" {
    for_each = { half = ["ACTUAL", 50], all = ["ACTUAL", 100], soon = ["FORECASTED", 100] }
    content {
      comparison_operator        = "GREATER_THAN"
      notification_type          = notification.value[0]
      threshold                  = notification.value[1]
      threshold_type             = "PERCENTAGE"
      subscriber_email_addresses = var.told
    }
  }
}

# Who did what in this account, and who wrote or deleted an Original file or
# touched a digest: docs/planning/FIXITY-PROCEDURE.md needs it. Nobody
# changes or removes it for a year.
resource "aws_s3_bucket" "trail" {
  bucket              = "${local.name}-trail-${var.account}"
  object_lock_enabled = true
}

resource "aws_s3_bucket_public_access_block" "trail" {
  bucket                  = aws_s3_bucket.trail.id
  block_public_acls       = true
  ignore_public_acls      = true
  block_public_policy     = true
  restrict_public_buckets = true
}

resource "aws_s3_bucket_versioning" "trail" {
  bucket = aws_s3_bucket.trail.id

  versioning_configuration {
    status = "Enabled"
  }
}

resource "aws_s3_bucket_object_lock_configuration" "trail" {
  bucket     = aws_s3_bucket.trail.id
  depends_on = [aws_s3_bucket_versioning.trail]

  rule {
    default_retention {
      mode = "COMPLIANCE"
      days = var.locks != null ? var.locks : 365
    }
  }
}

resource "aws_s3_bucket_lifecycle_configuration" "trail" {
  bucket     = aws_s3_bucket.trail.id
  depends_on = [aws_s3_bucket_versioning.trail]

  rule {
    id     = "expire"
    status = "Enabled"
    filter {
      prefix = ""
    }
    expiration {
      days = 366
    }
    noncurrent_version_expiration {
      noncurrent_days = 1
    }
  }
}

locals {
  trail = "arn:aws:cloudtrail:${var.region}:${var.account}:trail/${local.name}"
}

data "aws_iam_policy_document" "trail" {
  statement {
    sid       = "Asks"
    actions   = ["s3:GetBucketAcl"]
    resources = [aws_s3_bucket.trail.arn]

    principals {
      type        = "Service"
      identifiers = ["cloudtrail.amazonaws.com"]
    }
    condition {
      test     = "StringEquals"
      variable = "aws:SourceArn"
      values   = [local.trail]
    }
  }

  statement {
    sid       = "Writes"
    actions   = ["s3:PutObject"]
    resources = ["${aws_s3_bucket.trail.arn}/AWSLogs/${var.account}/*"]

    principals {
      type        = "Service"
      identifiers = ["cloudtrail.amazonaws.com"]
    }
    condition {
      test     = "StringEquals"
      variable = "aws:SourceArn"
      values   = [local.trail]
    }
  }
}

resource "aws_s3_bucket_policy" "trail" {
  bucket     = aws_s3_bucket.trail.id
  policy     = data.aws_iam_policy_document.trail.json
  depends_on = [aws_s3_bucket_public_access_block.trail]
}

resource "aws_cloudtrail" "here" {
  name                       = local.name
  s3_bucket_name             = aws_s3_bucket.trail.id
  is_multi_region_trail      = true
  enable_log_file_validation = true
  depends_on                 = [aws_s3_bucket_policy.trail]

  advanced_event_selector {
    name = "Everything done to the account"

    field_selector {
      field  = "eventCategory"
      equals = ["Management"]
    }
  }

  advanced_event_selector {
    name = "Every write and delete of a file that stays"

    field_selector {
      field  = "eventCategory"
      equals = ["Data"]
    }
    field_selector {
      field  = "resources.type"
      equals = ["AWS::S3::Object"]
    }
    field_selector {
      field  = "readOnly"
      equals = ["false"]
    }
    field_selector {
      field       = "resources.ARN"
      starts_with = [for name, rules in var.storage.buckets : "${aws_s3_bucket.ours[name].arn}/" if rules.versions]
    }
  }
}

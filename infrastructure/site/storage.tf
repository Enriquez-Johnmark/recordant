# The buckets and the owners of the keys, as scripts/storage_layout.py
# describes them (W3.1, D-188). The keys themselves are not made here: they
# would be in this code's record.

locals {
  # A bucket's name is one of a kind in all of AWS.
  bucket = { for name, _ in var.storage.buckets : name => "${name}-${var.environment}-${var.account}" }
}

resource "aws_s3_bucket" "ours" {
  for_each = var.storage.buckets
  bucket   = local.bucket[each.key]
  # Without a default, only what is put on legal hold is locked (D-235).
  object_lock_enabled = each.value.lock != null || each.value.holds

  lifecycle {
    prevent_destroy = true
  }
}

resource "aws_s3_bucket_public_access_block" "ours" {
  for_each                = local.bucket
  bucket                  = aws_s3_bucket.ours[each.key].id
  block_public_acls       = true
  ignore_public_acls      = true
  block_public_policy     = true
  restrict_public_buckets = true
}

resource "aws_s3_bucket_server_side_encryption_configuration" "ours" {
  for_each = local.bucket
  bucket   = aws_s3_bucket.ours[each.key].id

  rule {
    apply_server_side_encryption_by_default {
      sse_algorithm = "AES256"
    }
  }
}

resource "aws_s3_bucket_versioning" "ours" {
  for_each = { for name, rules in var.storage.buckets : name => rules if rules.versions }
  bucket   = aws_s3_bucket.ours[each.key].id

  versioning_configuration {
    status = "Enabled"
  }
}

resource "aws_s3_bucket_object_lock_configuration" "ours" {
  for_each   = { for name, rules in var.storage.buckets : name => rules.lock if rules.lock != null }
  bucket     = aws_s3_bucket.ours[each.key].id
  depends_on = [aws_s3_bucket_versioning.ours]

  rule {
    default_retention {
      mode  = "COMPLIANCE"
      days  = var.locks != null ? var.locks : each.value.Days
      years = var.locks != null ? null : each.value.Years
    }
  }
}

resource "aws_s3_bucket_lifecycle_configuration" "ours" {
  for_each   = var.storage.buckets
  bucket     = aws_s3_bucket.ours[each.key].id
  depends_on = [aws_s3_bucket_versioning.ours]

  rule {
    id     = "unfinished-uploads"
    status = "Enabled"
    filter {
      prefix = ""
    }
    abort_incomplete_multipart_upload {
      days_after_initiation = 7
    }
  }

  dynamic "rule" {
    for_each = each.value.expire != null ? [each.value.expire] : []
    content {
      id     = "expire"
      status = "Enabled"
      filter {
        prefix = ""
      }
      expiration {
        days = rule.value
      }
    }
  }

  dynamic "rule" {
    for_each = each.value.old_versions != null ? [each.value.old_versions] : []
    content {
      id     = "old-versions"
      status = "Enabled"
      filter {
        prefix = ""
      }
      noncurrent_version_expiration {
        noncurrent_days = rule.value
      }
    }
  }

  dynamic "rule" {
    for_each = each.value.old_versions != null ? [1] : []
    content {
      id     = "marks-of-nothing"
      status = "Enabled"
      filter {
        prefix = ""
      }
      expiration {
        expired_object_delete_marker = true
      }
    }
  }
}

resource "aws_s3_bucket_cors_configuration" "ours" {
  for_each = { for name, rules in var.storage.buckets : name => rules if rules.browser }
  bucket   = aws_s3_bucket.ours[each.key].id

  cors_rule {
    allowed_origins = ["https://${var.host}"]
    allowed_methods = ["PUT"]
    allowed_headers = ["*"]
    expose_headers  = ["ETag"]
    max_age_seconds = 3600
  }
}

data "aws_iam_policy_document" "bucket" {
  for_each = local.bucket

  statement {
    sid       = "OnlyEncryptedConnections"
    effect    = "Deny"
    actions   = ["s3:*"]
    resources = ["arn:aws:s3:::${each.value}", "arn:aws:s3:::${each.value}/*"]

    principals {
      type        = "*"
      identifiers = ["*"]
    }
    condition {
      test     = "Bool"
      variable = "aws:SecureTransport"
      values   = ["false"]
    }
  }

  # The mail service puts what arrives in the bucket for it, by our rule
  # alone (W10.4).
  dynamic "statement" {
    for_each = var.storage.buckets[each.key].mail && var.scan_to_email ? [1] : []
    content {
      sid       = "MailThatArrives"
      actions   = ["s3:PutObject"]
      resources = ["arn:aws:s3:::${each.value}/arrived/*"]

      principals {
        type        = "Service"
        identifiers = ["ses.amazonaws.com"]
      }
      condition {
        test     = "StringEquals"
        variable = "AWS:SourceAccount"
        values   = [var.account]
      }
      condition {
        test     = "StringEquals"
        variable = "AWS:SourceArn"
        values   = ["arn:aws:ses:${var.region}:${var.account}:receipt-rule-set/${local.scan_rules}:receipt-rule/${local.scan_rule}"]
      }
    }
  }
}

resource "aws_s3_bucket_policy" "ours" {
  for_each   = local.bucket
  bucket     = aws_s3_bucket.ours[each.key].id
  policy     = data.aws_iam_policy_document.bucket[each.key].json
  depends_on = [aws_s3_bucket_public_access_block.ours]
}

resource "aws_iam_user" "key" {
  for_each = var.storage.keys
  name     = "${local.name}-${each.key}"
}

resource "aws_iam_user_policy" "key" {
  for_each = var.storage.keys
  name     = "storage"
  user     = aws_iam_user.key[each.key].name

  policy = jsonencode({
    Version = "2012-10-17"
    Statement = [
      for resource, actions in each.value : {
        Effect = "Allow"
        Action = [for action in actions : "s3:${action}"]
        Resource = join("", [
          "arn:aws:s3:::", local.bucket[split("/", resource)[0]], trimprefix(resource, split("/", resource)[0]),
        ])
      }
    ]
  })
}

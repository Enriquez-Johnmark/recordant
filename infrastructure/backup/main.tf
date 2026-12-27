# The backup account (D-080): a vault and two buckets in another region, whose
# contents nobody removes early, whoever has the keys of the other accounts,
# and AWS neither. It is made before the site it is for.

terraform {
  required_version = "~> 1.12"

  required_providers {
    aws = {
      source  = "hashicorp/aws"
      version = "~> 6.0"
    }
  }

  backend "s3" {}
}

provider "aws" {
  region              = var.backup_region
  allowed_account_ids = [var.backup_account]

  default_tags {
    tags = { Project = "recordant", Environment = var.environment }
  }
}

variable "environment" {
  type = string

  validation {
    condition     = contains(["staging", "production"], var.environment)
    error_message = "Only staging and production."
  }
}

variable "account" {
  description = "The number of the account that sends its copies here."
  type        = string
}

variable "backup_account" {
  type = string
}

variable "backup_region" {
  type = string
}

variable "locks" {
  description = "As in the site: days for staging, in place of the real ones."
  type        = number
  default     = null

  validation {
    condition     = var.locks == null || var.environment != "production"
    error_message = "Production keeps what the layout says."
  }
}

variable "storage" {
  type = object({
    buckets = map(object({
      lock = optional(object({
        Days  = optional(number)
        Years = optional(number)
      }))
    }))
  })
}

locals {
  name   = "recordant-${var.environment}"
  copied = toset(["recordant-digests", "recordant-ledger"])
  bucket = { for name in local.copied : name => "${name}-${var.environment}-${var.backup_account}" }
}

resource "aws_kms_key" "copies" {
  description             = "The copies of ${local.name}"
  enable_key_rotation     = true
  deletion_window_in_days = 30
}

resource "aws_backup_vault" "copies" {
  name        = local.name
  kms_key_arn = aws_kms_key.copies.arn
}

# Three days after it is made nobody can loosen or remove this. A copy stays
# at least 35 days and at most 120 (D-081): a longer one would keep what
# someone asked us to erase.
resource "aws_backup_vault_lock_configuration" "copies" {
  backup_vault_name   = aws_backup_vault.copies.name
  min_retention_days  = 35
  max_retention_days  = 120
  changeable_for_days = var.environment == "production" ? 3 : null
}

data "aws_iam_policy_document" "vault" {
  statement {
    sid       = "TheSiteSendsItsCopies"
    actions   = ["backup:CopyIntoBackupVault"]
    resources = ["*"]

    principals {
      type        = "AWS"
      identifiers = ["arn:aws:iam::${var.account}:root"]
    }
  }
}

resource "aws_backup_vault_policy" "copies" {
  backup_vault_name = aws_backup_vault.copies.name
  policy            = data.aws_iam_policy_document.vault.json
}

resource "aws_s3_bucket" "copies" {
  for_each            = local.bucket
  bucket              = each.value
  object_lock_enabled = true

  lifecycle {
    prevent_destroy = true
  }
}

resource "aws_s3_bucket_public_access_block" "copies" {
  for_each                = local.copied
  bucket                  = aws_s3_bucket.copies[each.key].id
  block_public_acls       = true
  ignore_public_acls      = true
  block_public_policy     = true
  restrict_public_buckets = true
}

resource "aws_s3_bucket_versioning" "copies" {
  for_each = local.copied
  bucket   = aws_s3_bucket.copies[each.key].id

  versioning_configuration {
    status = "Enabled"
  }
}

resource "aws_s3_bucket_object_lock_configuration" "copies" {
  for_each   = local.copied
  bucket     = aws_s3_bucket.copies[each.key].id
  depends_on = [aws_s3_bucket_versioning.copies]

  rule {
    default_retention {
      mode  = "COMPLIANCE"
      days  = var.locks != null ? var.locks : var.storage.buckets[each.key].lock.Days
      years = var.locks != null ? null : var.storage.buckets[each.key].lock.Years
    }
  }
}

data "aws_iam_policy_document" "bucket" {
  for_each = local.bucket

  statement {
    sid       = "TheSiteSendsItsCopies"
    actions   = ["s3:ObjectOwnerOverrideToBucketOwner", "s3:ReplicateObject", "s3:ReplicateTags"]
    resources = ["arn:aws:s3:::${each.value}/*"]

    principals {
      type        = "AWS"
      identifiers = ["arn:aws:iam::${var.account}:root"]
    }
    condition {
      test     = "ArnEquals"
      variable = "aws:PrincipalArn"
      values   = ["arn:aws:iam::${var.account}:role/${local.name}-copies"]
    }
  }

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
}

resource "aws_s3_bucket_policy" "copies" {
  for_each   = local.copied
  bucket     = aws_s3_bucket.copies[each.key].id
  policy     = data.aws_iam_policy_document.bucket[each.key].json
  depends_on = [aws_s3_bucket_public_access_block.copies]
}

# The Activity log's fingerprints and the ledger of permanent deletes, copied
# as they are written to the backup account in the other region (D-080,
# D-100): after a disaster they say what was lost and what must stay deleted.

locals {
  copied = toset(["recordant-digests", "recordant-ledger"])
  copy   = { for name in local.copied : name => "${name}-${var.environment}-${var.backup_account}" }
}

data "aws_iam_policy_document" "is_storage" {
  statement {
    actions = ["sts:AssumeRole"]

    principals {
      type        = "Service"
      identifiers = ["s3.amazonaws.com"]
    }
  }
}

resource "aws_iam_role" "copies" {
  name               = "${local.name}-copies"
  assume_role_policy = data.aws_iam_policy_document.is_storage.json
}

data "aws_iam_policy_document" "copies" {
  statement {
    actions   = ["s3:GetReplicationConfiguration", "s3:ListBucket"]
    resources = [for name in local.copied : aws_s3_bucket.ours[name].arn]
  }

  statement {
    actions = [
      "s3:GetObjectLegalHold",
      "s3:GetObjectRetention",
      "s3:GetObjectVersionAcl",
      "s3:GetObjectVersionForReplication",
      "s3:GetObjectVersionTagging",
    ]
    resources = [for name in local.copied : "${aws_s3_bucket.ours[name].arn}/*"]
  }

  # A deletion is never copied: there is no right to it here.
  statement {
    actions   = ["s3:ObjectOwnerOverrideToBucketOwner", "s3:ReplicateObject", "s3:ReplicateTags"]
    resources = [for name in local.copied : "arn:aws:s3:::${local.copy[name]}/*"]
  }
}

resource "aws_iam_role_policy" "copies" {
  name   = "copies"
  role   = aws_iam_role.copies.id
  policy = data.aws_iam_policy_document.copies.json
}

resource "aws_s3_bucket_replication_configuration" "copies" {
  for_each   = local.copied
  bucket     = aws_s3_bucket.ours[each.key].id
  role       = aws_iam_role.copies.arn
  depends_on = [aws_s3_bucket_versioning.ours]

  rule {
    id       = "to-the-backup-account"
    priority = 1
    status   = "Enabled"
    filter {}

    delete_marker_replication {
      status = "Disabled"
    }

    destination {
      bucket  = "arn:aws:s3:::${local.copy[each.key]}"
      account = var.backup_account

      access_control_translation {
        owner = "Destination"
      }
    }
  }
}

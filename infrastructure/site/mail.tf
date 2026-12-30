# Our emails, and what proves to others that they are ours.

resource "aws_sesv2_email_identity" "ours" {
  email_identity = var.domain

  dkim_signing_attributes {
    next_signing_key_length = "RSA_2048_BIT"
  }
}

resource "aws_sesv2_email_identity_mail_from_attributes" "ours" {
  email_identity         = aws_sesv2_email_identity.ours.email_identity
  mail_from_domain       = "mail.${var.domain}"
  behavior_on_mx_failure = "REJECT_MESSAGE"
}

resource "aws_route53_record" "dkim" {
  count   = 3
  zone_id = aws_route53_zone.ours.zone_id
  name    = "${aws_sesv2_email_identity.ours.dkim_signing_attributes[0].tokens[count.index]}._domainkey.${var.domain}"
  type    = "CNAME"
  records = ["${aws_sesv2_email_identity.ours.dkim_signing_attributes[0].tokens[count.index]}.dkim.amazonses.com"]
  ttl     = 3600
}

resource "aws_route53_record" "bounces" {
  zone_id = aws_route53_zone.ours.zone_id
  name    = "mail.${var.domain}"
  type    = "MX"
  records = ["10 feedback-smtp.${var.region}.amazonses.com"]
  ttl     = 3600
}

# Only Amazon SES sends for the app, from the first of these. From the domain
# itself, whose emails pass by their signature, only who keeps our own mail.
resource "aws_route53_record" "senders" {
  for_each = {
    "mail.${var.domain}" = "v=spf1 include:amazonses.com -all"
    (var.domain)         = join(" ", concat(["v=spf1"], [for one in var.also_sends : "include:${one}"], ["-all"]))
  }
  zone_id = aws_route53_zone.ours.zone_id
  name    = each.key
  type    = "TXT"
  records = [each.value]
  ttl     = 3600
}

# An email that claims to be ours and is not signed by us is refused.
resource "aws_route53_record" "dmarc" {
  zone_id = aws_route53_zone.ours.zone_id
  name    = "_dmarc.${var.domain}"
  type    = "TXT"
  records = ["v=DMARC1; p=reject; adkim=s; aspf=r"]
  ttl     = 3600
}

# Scans that people send by email (W10.4, D-256), to addresses at a domain of
# their own: nothing else is taken in. Each message is put in the bucket for
# the worker, and no server of ours is reached from outside.
locals {
  scan_domain = "in.${var.domain}"
  scan_rules  = "${local.name}-scans"
  scan_rule   = "keep"
}

resource "aws_sesv2_email_identity" "scans" {
  count          = var.scan_to_email ? 1 : 0
  email_identity = local.scan_domain

  dkim_signing_attributes {
    next_signing_key_length = "RSA_2048_BIT"
  }
}

resource "aws_route53_record" "scans_dkim" {
  count   = var.scan_to_email ? 3 : 0
  zone_id = aws_route53_zone.ours.zone_id
  name    = "${aws_sesv2_email_identity.scans[0].dkim_signing_attributes[0].tokens[count.index]}._domainkey.${local.scan_domain}"
  type    = "CNAME"
  records = ["${aws_sesv2_email_identity.scans[0].dkim_signing_attributes[0].tokens[count.index]}.dkim.amazonses.com"]
  ttl     = 3600
}

resource "aws_route53_record" "scans" {
  count   = var.scan_to_email ? 1 : 0
  zone_id = aws_route53_zone.ours.zone_id
  name    = local.scan_domain
  type    = "MX"
  records = ["10 inbound-smtp.${var.region}.amazonaws.com"]
  ttl     = 3600
}

# Nobody sends from there.
resource "aws_route53_record" "scans_send_nothing" {
  count   = var.scan_to_email ? 1 : 0
  zone_id = aws_route53_zone.ours.zone_id
  name    = local.scan_domain
  type    = "TXT"
  records = ["v=spf1 -all"]
  ttl     = 3600
}

resource "aws_ses_receipt_rule_set" "scans" {
  count         = var.scan_to_email ? 1 : 0
  rule_set_name = local.scan_rules
}

resource "aws_ses_active_receipt_rule_set" "scans" {
  count         = var.scan_to_email ? 1 : 0
  rule_set_name = aws_ses_receipt_rule_set.scans[0].rule_set_name
}

resource "aws_ses_receipt_rule" "scans" {
  count         = var.scan_to_email ? 1 : 0
  name          = local.scan_rule
  rule_set_name = aws_ses_receipt_rule_set.scans[0].rule_set_name
  recipients    = [local.scan_domain]
  enabled       = true
  scan_enabled  = true
  tls_policy    = "Require"

  s3_action {
    bucket_name       = aws_s3_bucket.ours["recordant-mail"].id
    object_key_prefix = "arrived/"
    position          = 1
  }

  # It tries to write there before it takes the rule.
  depends_on = [aws_s3_bucket_policy.ours]
}

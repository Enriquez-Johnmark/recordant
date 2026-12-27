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

# The one way in: the address, its certificate, the load balancer and what is
# refused before it reaches us.

resource "aws_route53_zone" "ours" {
  name = var.domain

  lifecycle {
    prevent_destroy = true
  }
}

resource "aws_acm_certificate" "here" {
  domain_name       = var.host
  validation_method = "DNS"

  lifecycle {
    create_before_destroy = true
  }
}

resource "aws_route53_record" "certificate" {
  for_each = {
    for one in aws_acm_certificate.here.domain_validation_options : one.domain_name => one
  }
  zone_id = aws_route53_zone.ours.zone_id
  name    = each.value.resource_record_name
  type    = each.value.resource_record_type
  records = [each.value.resource_record_value]
  ttl     = 300
}

# Waits until the domain points to us: the first time, its registrar has to be
# told the names of the zone (README.md).
resource "aws_acm_certificate_validation" "here" {
  certificate_arn         = aws_acm_certificate.here.arn
  validation_record_fqdns = [for record in aws_route53_record.certificate : record.fqdn]
}

# Only Amazon may make a certificate for our names.
resource "aws_route53_record" "certificates_by" {
  zone_id = aws_route53_zone.ours.zone_id
  name    = var.domain
  type    = "CAA"
  records = ["0 issue \"amazon.com\"", "0 issuewild \";\""]
  ttl     = 3600
}

resource "aws_lb" "here" {
  name                       = local.name
  load_balancer_type         = "application"
  internal                   = false
  subnets                    = aws_subnet.servers[*].id
  security_groups            = [aws_security_group.balancer.id]
  drop_invalid_header_fields = true
  enable_deletion_protection = true
  # Less than the web server's own 75 seconds, so that it never hands over a
  # request on a connection that is being closed.
  idle_timeout = 60
}

resource "aws_lb_target_group" "web" {
  name                 = "${local.name}-web"
  vpc_id               = aws_vpc.here.id
  port                 = 8000
  protocol             = "HTTP"
  target_type          = "instance"
  deregistration_delay = 30

  health_check {
    path                = "/up"
    matcher             = "200"
    interval            = 15
    healthy_threshold   = 2
    unhealthy_threshold = 3
  }
}

resource "aws_lb_target_group_attachment" "web" {
  count            = var.web_servers
  target_group_arn = aws_lb_target_group.web.arn
  target_id        = aws_instance.web[count.index].id
  port             = 8000
}

resource "aws_lb_listener" "https" {
  load_balancer_arn = aws_lb.here.arn
  port              = 443
  protocol          = "HTTPS"
  # TLS 1.2 and 1.3, and no older cipher.
  ssl_policy      = "ELBSecurityPolicy-TLS13-1-2-2021-06"
  certificate_arn = aws_acm_certificate_validation.here.certificate_arn

  # A request that asks for another name is not for us.
  default_action {
    type = "fixed-response"
    fixed_response {
      content_type = "text/plain"
      status_code  = "404"
    }
  }
}

resource "aws_lb_listener_rule" "ours" {
  listener_arn = aws_lb_listener.https.arn
  priority     = 1

  action {
    type             = "forward"
    target_group_arn = aws_lb_target_group.web.arn
  }

  condition {
    host_header {
      values = [var.host]
    }
  }
}

resource "aws_lb_listener" "http" {
  load_balancer_arn = aws_lb.here.arn
  port              = 80
  protocol          = "HTTP"

  default_action {
    type = "redirect"
    redirect {
      port        = "443"
      protocol    = "HTTPS"
      status_code = "HTTP_301"
    }
  }
}

resource "aws_route53_record" "app" {
  zone_id = aws_route53_zone.ours.zone_id
  name    = var.host
  type    = "A"

  alias {
    name                   = aws_lb.here.dns_name
    zone_id                = aws_lb.here.zone_id
    evaluate_target_health = false
  }
}

# The firewall for the web. It keeps no record of requests, whose addresses
# would say which company opened what.
resource "aws_wafv2_web_acl" "here" {
  name  = local.name
  scope = "REGIONAL"

  default_action {
    allow {}
  }

  # The app has its own limits for sign-in and links; this one is for a
  # flood. An office behind one address stays well below it.
  rule {
    name     = "flood"
    priority = 1

    action {
      block {}
    }

    statement {
      rate_based_statement {
        limit              = 3000
        aggregate_key_type = "IP"
      }
    }

    visibility_config {
      cloudwatch_metrics_enabled = true
      metric_name                = "flood"
      sampled_requests_enabled   = false
    }
  }

  rule {
    name     = "known-attackers"
    priority = 2

    override_action {
      none {}
    }

    statement {
      managed_rule_group_statement {
        vendor_name = "AWS"
        name        = "AWSManagedRulesAmazonIpReputationList"
      }
    }

    visibility_config {
      cloudwatch_metrics_enabled = true
      metric_name                = "known-attackers"
      sampled_requests_enabled   = false
    }
  }

  rule {
    name     = "known-attacks"
    priority = 3

    override_action {
      none {}
    }

    statement {
      managed_rule_group_statement {
        vendor_name = "AWS"
        name        = "AWSManagedRulesKnownBadInputsRuleSet"
      }
    }

    visibility_config {
      cloudwatch_metrics_enabled = true
      metric_name                = "known-attacks"
      sampled_requests_enabled   = false
    }
  }

  visibility_config {
    cloudwatch_metrics_enabled = true
    metric_name                = local.name
    sampled_requests_enabled   = false
  }
}

resource "aws_wafv2_web_acl_association" "here" {
  resource_arn = aws_lb.here.arn
  web_acl_arn  = aws_wafv2_web_acl.here.arn
}

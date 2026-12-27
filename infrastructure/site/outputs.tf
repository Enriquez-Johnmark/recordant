# What the servers' settings and the people who set this up need to know.

output "name_servers" {
  description = "What the domain's registrar is told."
  value       = aws_route53_zone.ours.name_servers
}

output "buckets" {
  value = local.bucket
}

output "key_owners" {
  description = "Whose keys scripts/infrastructure.sh keys makes."
  value       = { for name, user in aws_iam_user.key : name => user.name }
}

output "settings" {
  description = "Where each server reads its settings."
  value       = local.settings
}

output "settings_key" {
  value = aws_kms_key.data.arn
}

output "database" {
  value = aws_db_instance.here.address
}

output "database_administrator" {
  description = "Where AWS keeps the administrator's password."
  value       = aws_db_instance.here.master_user_secret[0].secret_arn
}

output "trusted_proxies" {
  description = "TRUSTED_PROXIES of the web servers: where the load balancer's addresses are."
  value       = join(",", aws_subnet.servers[*].cidr_block)
}

output "releases" {
  value = aws_s3_bucket.releases.id
}

output "servers" {
  value = concat(aws_instance.web[*].id, [aws_instance.worker.id])
}

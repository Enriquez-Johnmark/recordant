# Production as the pilot of our own company needs it (HOSTING-OPTIONS.md).
# From the first paying client: web_servers = 2 and standby = true. The rest
# is in production.private.tfvars.json (README.md).
environment   = "production"
backup_region = "ap-northeast-1"
web_servers   = 1
web_type      = "t3.small"
worker_type   = "t3.xlarge"
database_type = "db.t4g.medium"
database_gb   = 20
standby       = false
budget        = 350

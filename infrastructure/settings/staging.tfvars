# Staging: small, on when we try something, with made-up companies alone. The
# rest is in staging.private.tfvars.json (README.md).
environment   = "staging"
backup_region = "ap-northeast-1"
web_servers   = 1
web_type      = "t3.small"
worker_type   = "t3.xlarge"
database_type = "db.t4g.medium"
database_gb   = 20
standby       = false
budget        = 100
locks         = 1

# Our AWS set-up (W7.7, D-187, D-209). README.md says how it is used.

terraform {
  required_version = "~> 1.12"

  required_providers {
    aws = {
      source  = "hashicorp/aws"
      version = "~> 6.0"
    }
  }

  # The record of what was made, in a bucket of the same account.
  # scripts/infrastructure.sh names it.
  backend "s3" {}
}

provider "aws" {
  region              = var.region
  allowed_account_ids = [var.account]

  default_tags {
    tags = local.tags
  }
}

# Route 53 measures from there alone whether an address answers.
provider "aws" {
  alias               = "health"
  region              = "us-east-1"
  allowed_account_ids = [var.account]

  default_tags {
    tags = local.tags
  }
}

locals {
  name = "recordant-${var.environment}"
  tags = { Project = "recordant", Environment = var.environment }
}

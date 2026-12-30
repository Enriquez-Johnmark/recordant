variable "environment" {
  description = "staging or production. Each has an AWS account of its own."
  type        = string

  validation {
    condition     = contains(["staging", "production"], var.environment)
    error_message = "Only staging and production."
  }
}

variable "account" {
  description = "The number of the AWS account. Nothing is made in another."
  type        = string
}

variable "backup_account" {
  description = "The number of the account that keeps the locked copies."
  type        = string
}

variable "region" {
  description = "Where everything is (D-187)."
  type        = string
  default     = "ap-southeast-1"
}

variable "backup_region" {
  description = "Where the locked copies are (D-080)."
  type        = string
}

variable "host" {
  description = "The app's address, such as app.example.com."
  type        = string
}

variable "domain" {
  description = "The domain of that address and of our emails, such as example.com."
  type        = string
}

variable "told" {
  description = "The email addresses told of trouble and of costs."
  type        = list(string)

  validation {
    condition     = length(var.told) > 0
    error_message = "Somebody must be told."
  }
}

variable "also_sends" {
  description = "Who else sends emails from the domain, by the name to include in its SPF record, such as _spf.google.com for our own mailboxes."
  type        = list(string)
  default     = []
}

variable "budget" {
  description = "US dollars a month above which we are told. It stops nothing."
  type        = number
}

variable "web_servers" {
  type = number
}

variable "web_type" {
  type = string
}

variable "worker_type" {
  description = "An x86 type with 16 GB: the virus scanner's image is for no other."
  type        = string
}

variable "database_type" {
  type = string
}

variable "database_gb" {
  type = number
}

variable "standby" {
  description = "Whether the database has a standby in the other building."
  type        = bool
}

variable "image" {
  description = "Where AWS says which system image is the newest Ubuntu 24.04."
  type        = string
  default     = "/aws/service/canonical/ubuntu/server/24.04/stable/current/amd64/hvm/ebs-gp3/ami-id"
}

variable "locks" {
  description = "Days for which locked files stay, in place of the years of the layout. For staging alone: nobody, AWS included, removes a locked file early, and its account could not be closed for 10 years."
  type        = number
  default     = null

  validation {
    condition     = var.locks == null || var.environment != "production"
    error_message = "Production keeps what the layout says."
  }
}

variable "scan_to_email" {
  description = "Whether mail to in.<domain> is taken in, for companies that send scans by email (W10.4)."
  type        = bool
  default     = false
}

# From scripts/storage_layout.py, which scripts/infrastructure.sh asks.
variable "storage" {
  description = "Our buckets, and what each key may do."
  type = object({
    buckets = map(object({
      versions     = optional(bool, false)
      browser      = optional(bool, false)
      expire       = optional(number)
      old_versions = optional(number)
      holds        = optional(bool, false)
      mail         = optional(bool, false)
      lock = optional(object({
        Days  = optional(number)
        Years = optional(number)
      }))
    }))
    keys = map(map(list(string)))
  })
}

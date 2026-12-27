variable "ingress_mode" {
  description = "Named Cloudflare Tunnel (tunnel) or zero-domain Cloudflare Pages with Caddy (pages)."
  type        = string
  nullable    = false

  validation {
    condition     = contains(["tunnel", "pages"], var.ingress_mode)
    error_message = "ingress_mode must be tunnel or pages."
  }
}

variable "project_name" {
  description = "Stable Compose project name; keep it unchanged to retain the same named volumes."
  type        = string
  default     = "acpc"
  nullable    = false

  validation {
    condition     = can(regex("^[a-z0-9][a-z0-9_-]{0,39}$", var.project_name))
    error_message = "project_name must be 1-40 lowercase letters, digits, underscores or hyphens, starting with a letter or digit."
  }
}

variable "build_profile" {
  description = "Build the image from the local release or debug binary; leave it out to run the published image of the env file."
  type        = string
  default     = null

  validation {
    condition     = contains(["release", "debug"], coalesce(var.build_profile, "release"))
    error_message = "build_profile must be release or debug."
  }
}

variable "deployment_revision" {
  description = "Nonsecret marker to increment after changing private configuration or rotating credentials."
  type        = number
  default     = 1
  nullable    = false

  validation {
    condition     = var.deployment_revision >= 1 && floor(var.deployment_revision) == var.deployment_revision
    error_message = "deployment_revision must be a positive integer."
  }
}

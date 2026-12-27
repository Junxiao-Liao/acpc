terraform {
  required_version = ">= 1.6.0"
}

locals {
  builds_image  = var.build_profile != null
  compose_files = concat(["compose.${var.ingress_mode}.yml"], local.builds_image ? ["compose.build.yml"] : [])
  env_file      = var.ingress_mode == "tunnel" ? ".env" : ".env.pages"
  host_binary   = local.builds_image ? "target/${var.build_profile}/acpc-host" : null
}

resource "terraform_data" "compose_release" {
  triggers_replace = {
    project   = var.project_name
    ingress   = var.ingress_mode
    revision  = var.deployment_revision
    compose   = [for file in local.compose_files : filesha256("${path.module}/../${file}")]
    caddyfile = var.ingress_mode == "pages" ? filesha256("${path.module}/../Caddyfile") : null
    image = !local.builds_image ? null : {
      dockerfile    = filesha256("${path.module}/../Dockerfile")
      context_rules = filesha256("${path.module}/../Dockerfile.dockerignore")
      binary        = filesha256("${path.module}/../../${local.host_binary}")
      web_app       = filesha256("${path.module}/../../web/dist/index.html")
    }
  }

  provisioner "local-exec" {
    working_dir = abspath("${path.module}/..")
    interpreter = ["/bin/bash", "-c"]
    environment = {
      ACPC_HOST_BINARY = local.host_binary
      ACPC_PROJECT     = var.project_name
      ACPC_COMPOSE     = join(" ", [for file in local.compose_files : "--file ${file}"])
      ACPC_BUILD       = local.builds_image ? "--build" : ""
      ACPC_ENV         = local.env_file
    }
    command = <<-EOT
      set -eu
      unset COMPOSE_ENV_FILES ACPC_HOST_IMAGE CLOUDFLARED_IMAGE ACPC_TUNNEL_TOKEN_FILE CADDY_IMAGE ACPC_ORIGIN_HOST ACPC_ORIGIN_SECRET ACPC_PUBLIC_HOST
      test -s "$ACPC_ENV" && test -s auth.json && test -s host.env || {
        printf '%s\n' 'Configure the ingress env file, auth.json and host.env before applying.' >&2
        exit 1
      }
      podman compose --project-name "$ACPC_PROJECT" --env-file "$ACPC_ENV" $ACPC_COMPOSE config --quiet
      podman compose --project-name "$ACPC_PROJECT" --env-file "$ACPC_ENV" $ACPC_COMPOSE up -d $ACPC_BUILD --remove-orphans --force-recreate
    EOT
  }
}

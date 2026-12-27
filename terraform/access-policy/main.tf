# Provider-free. A release combines this output with its existing OIDC and engine values.
variable "policy" {
  description = "Aster policy v1. Supply token environment names only, never token values."
  nullable    = false
  type = object({
    revision = string
    groups = map(object({
      profile  = string
      catalogs = list(string)
      compute  = list(object({ catalog = string, engine = string }))
      ai       = list(object({ model = string, action = string }))
    }))
    models = map(object({ model = string, base_url = string, token_env = string }))
  })

  validation {
    condition = alltrue([
      for group in values(var.policy.groups) :
      contains(["admin", "user"], group.profile) &&
      alltrue([for grant in group.compute : contains(group.catalogs, grant.catalog)]) &&
      alltrue([for grant in group.ai :
        contains(keys(var.policy.models), grant.model) && contains(["chat", "generate_sql"], grant.action)
      ])
    ])
    error_message = "Use an admin or user profile, a catalog granted to this group, and known model/action pairs."
  }

  validation {
    condition = alltrue([
      for model in values(var.policy.models) :
      can(regex("^ASTER_AI_TOKEN_[A-Z0-9_]+$", model.token_env)) &&
      can(regex("^https://[^/?#@]+(/v1)?$", model.base_url))
    ])
    error_message = "Use ASTER_AI_TOKEN_* references and HTTPS AI origins without embedded credentials."
  }
}

locals {
  policy_json = jsonencode(merge(var.policy, { version = 1 }))
}

output "helm_values" {
  description = "Merge into server.managedAccess with release-specific identity and Secret references."
  value = {
    server = {
      managedAccess = {
        policyJson = local.policy_json
        sha256     = sha256(local.policy_json)
      }
    }
  }
}

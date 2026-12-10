# Terraform Provider for FusionPanel (`terraform-provider-fusionpanel`)

Deterministic Terraform provider scaffold for managing FusionPanel control-plane resources via HCL and state-tracked `plan` / `apply` / `destroy` workflows.

## Supported Resources

- `fusionpanel_node`
- `fusionpanel_website`
- `fusionpanel_dns_zone`
- `fusionpanel_database`
- `fusionpanel_container`
- `fusionpanel_rbac_role`

## Example Usage

```hcl
terraform {
  required_providers {
    fusionpanel = {
      source  = "fusionpanel/controlplane"
      version = "~> 1.0"
    }
  }
}

resource "fusionpanel_website" "marketing" {
  domain = "marketing.example.com"
  kind   = "static"
}

resource "fusionpanel_database" "app_db" {
  name   = "app_prod"
  engine = "postgresql"
}
```
